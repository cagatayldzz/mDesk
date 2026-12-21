//! Looking at another computer's screen.

use crate::{
  browser::{Tab, Workspace},
  home::Home,
};
use futures::StreamExt as _;
use gpui_kit::{
  component::{
    button::Button,
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle},
    ActiveTheme as _,
  },
  *,
};
use std::sync::Arc;
use ws_capture::{Decoder, Picture};
use ws_link::{Peer, Viewer, ViewerEvent};

/// How far the connection got.
enum Stage {
  Connecting,
  /// The other person compares this code.
  Waiting(SharedString),
  Watching,
  /// Over, with what to say about it.
  Ended(SharedString),
}

/// Facts about the connection.
impl Viewing {
  /// Chat is offered only once the host approves this connection.
  pub(crate) fn approved(&self) -> bool {
    matches!(self.stage, Stage::Watching)
  }

  /// The name of the other computer.
  pub(crate) fn name(&self) -> &SharedString {
    &self.name
  }
}

/// A connection to another computer.
pub(crate) struct Viewing {
  name: SharedString,
  /// The browser tabs beside the screen; they end with the connection.
  pub(crate) browser: Workspace,
  /// Messages queued in this approved session.
  pub(crate) messages: crate::chat::History,
  stage: Stage,
  /// The newest picture.
  image: Option<Arc<RenderImage>>,
  /// Disconnects when dropped.
  pub(crate) viewer: Viewer,
  /// Follows what the host sends.
  _events: Task<()>,
}

/// Turn a decoded picture into what GPUI draws.
fn render_image(picture: Picture) -> Option<Arc<RenderImage>> {
  let pixels = image::RgbaImage::from_raw(picture.width, picture.height, picture.bgra)?;
  Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

/// Viewing another screen.
impl Home {
  /// Asks to see a computer's screen.
  pub(crate) fn view(&mut self, peer: Peer, window: &mut Window, cx: &mut Context<Self>) {
    self.disconnect(cx);
    self.chat.clear(window, cx);
    let connected = Viewer::connect(&self.name, peer.addresses).map_err(|error| error.to_string());
    let (viewer, mut events, mut decoder) = match connected.and_then(|(viewer, events)| Ok((viewer, events, Decoder::new()?))) {
      Ok(parts) => parts,
      Err(error) => {
        self.error = Some(format!("Could not connect: {error}").into());
        cx.notify();
        return;
      }
    };
    let task = cx.spawn(async move |this, cx| {
      while let Some(event) = events.next().await {
        let picture = match event {
          // Decoding is slow enough to keep off the interface thread; the decoder travels there and back.
          ViewerEvent::Video(unit) => {
            let (returned, decoded) = cx
              .background_executor()
              .spawn(async move {
                let decoded = decoder.decode(&unit).map(|picture| picture.and_then(render_image));
                (decoder, decoded)
              })
              .await;
            decoder = returned;
            Some(decoded)
          }
          other => {
            if this.update(cx, |this, cx| this.viewer_event(other, cx)).is_err() {
              break;
            }
            None
          }
        };
        match picture {
          Some(Ok(Some(image))) => {
            if this.update(cx, |this, cx| this.show(image, cx)).is_err() {
              break;
            }
          }
          Some(Err(error)) => {
            let _ = this.update(cx, |this, cx| this.end(error.into(), cx));
            break;
          }
          _ => {}
        }
      }
    });
    self.viewing = Some(Viewing {
      name: peer.name.into(),
      browser: Workspace::default(),
      messages: crate::chat::History::default(),
      stage: Stage::Connecting,
      image: None,
      viewer,
      _events: task,
    });
    cx.notify();
  }

  /// Replace the picture and free the previous one's texture.
  fn show(&mut self, image: Arc<RenderImage>, cx: &mut Context<Self>) {
    if let Some(viewing) = self.viewing.as_mut() {
      if let Some(previous) = viewing.image.replace(image) {
        cx.drop_image(previous, None);
      }
      cx.notify();
    }
  }

  /// Say why the connection is over and remove the picture.
  fn end(&mut self, reason: SharedString, cx: &mut Context<Self>) {
    if let Some(viewing) = self.viewing.as_mut() {
      viewing.stage = Stage::Ended(reason);
      if let Some(image) = viewing.image.take() {
        cx.drop_image(image, None);
      }
      cx.notify();
    }
  }

  /// Follow the connection's progress.
  fn viewer_event(&mut self, event: ViewerEvent, cx: &mut Context<Self>) {
    let stage = match event {
      ViewerEvent::Code { code, .. } => Stage::Waiting(code.into()),
      ViewerEvent::Accepted => Stage::Watching,
      ViewerEvent::Rejected => return self.end("The request was not allowed".into(), cx),
      ViewerEvent::Closed(reason) => return self.end(reason.map_or("The other Mac ended the connection".into(), Into::into), cx),
      ViewerEvent::Video(_) => return,
    };
    if let Some(viewing) = self.viewing.as_mut() {
      viewing.stage = stage;
      cx.notify();
    }
  }

  /// Leave the other computer.
  pub(crate) fn disconnect(&mut self, cx: &mut Context<Self>) {
    if let Some(image) = self.viewing.take().and_then(|viewing| viewing.image) {
      cx.drop_image(image, None);
    }
    cx.notify();
  }

  /// The other screen, or how far the connection got.
  pub(crate) fn viewing_page(&self, cx: &mut Context<Self>) -> AnyElement {
    let Some(viewing) = &self.viewing else {
      return div().into_any_element();
    };
    let message = |title: SharedString, description: SharedString| {
      Empty::new()
        .flex_1()
        .header(EmptyHeader::new().title(EmptyTitle::new().child(title)).description(EmptyDescription::new().child(description)))
        .into_any_element()
    };
    let content = match (&viewing.stage, &viewing.image) {
      (Stage::Connecting, _) => message("Connecting…".into(), "Reaching the other Mac. This takes a moment.".into()),
      (Stage::Waiting(code), _) => {
        message(code.clone(), "Waiting for approval. On the other Mac, compare this code with the one shown there and choose Allow.".into())
      }
      (Stage::Watching, None) => message("Waiting for the picture…".into(), "Approved. The first picture arrives in a second or two.".into()),
      (Stage::Watching, Some(image)) => {
        // The frame takes the space that is left. Its height comes from the flex layout and is not a definite size, so a
        // percentage-sized child would grow to the picture's own size and spill out. The picture is therefore pinned to
        // the frame's edges, which makes it fit the frame while keeping its shape.
        div()
          .flex_1()
          .min_h_0()
          .relative()
          .overflow_hidden()
          .child(img(image.clone()).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Contain))
          .into_any_element()
      }
      (Stage::Ended(reason), _) => message("Disconnected".into(), format!("{reason}. Choose “View screen” on the start page to try again.").into()),
    };
    // The strip holds the other screen and the browser tabs; closing the connection stays at its right.
    let strip = div()
      .flex()
      .items_center()
      .justify_between()
      .gap_3()
      .px_3()
      .py_1p5()
      .border_b_1()
      .border_color(cx.theme().border)
      .child(self.tab_strip(viewing.name().clone(), cx))
      .child(Button::new("disconnect").label("Close").on_click(cx.listener(|this, _, _, cx| this.disconnect(cx))));
    // A browser tab replaces the screen; the connection carries on behind it.
    let content = match viewing.browser.tab {
      Tab::Screen => content,
      Tab::Browser(id) => self.browser_page(id, cx),
    };
    div().flex_1().min_h_0().flex().flex_col().child(strip).child(content).into_any_element()
  }
}
