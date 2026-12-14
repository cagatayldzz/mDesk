//! Showing this screen: switching it on, answering requests and seeing who watches.

use crate::home::Home;
use futures::StreamExt as _;
use gpui_kit::{
  component::{
    button::{Button, ButtonVariants as _},
    ActiveTheme as _,
  },
  *,
};
use std::{collections::BTreeMap, sync::Arc};
use ws_capture::MainDisplay;
use ws_link::{Advertisement, Host, HostEvent};

/// Someone who asked to see the screen.
struct Request {
  name: SharedString,
  code: SharedString,
}

/// This screen being shared.
pub(crate) struct Sharing {
  /// Withdraws the announcement when dropped, before the host closes.
  advertisement: Advertisement,
  host: Host,
  /// Waiting for an answer, by connection.
  requests: BTreeMap<u64, Request>,
  /// Receiving the screen now, by connection.
  watching: BTreeMap<u64, SharedString>,
  /// Follows what happens at the host.
  _events: Task<()>,
}

/// Facts about the sharing.
impl Sharing {
  /// The random value under which this computer announced itself.
  pub(crate) fn id(&self) -> &str {
    self.advertisement.id()
  }
}

/// Sharing this screen.
impl Home {
  /// Switches sharing on or off.
  pub(crate) fn set_sharing(&mut self, share: bool, cx: &mut Context<Self>) {
    if !share {
      self.sharing = None;
    } else if self.sharing.is_none() {
      match self.start_sharing(cx) {
        Ok(sharing) => {
          self.sharing = Some(sharing);
          self.error = None;
        }
        Err(error) => self.error = Some(error.into()),
      }
    }
    cx.notify();
  }

  /// Listen for viewers and announce it on the network.
  fn start_sharing(&mut self, cx: &mut Context<Self>) -> Result<Sharing, String> {
    let network = self.network.as_ref().ok_or("Network discovery is not running")?;
    let failed = |error: std::io::Error| format!("Could not share the screen: {error}");
    let (host, mut events) = Host::start(&self.name, Arc::new(MainDisplay)).map_err(failed)?;
    let advertisement = network.advertise(&self.name, host.port()).map_err(failed)?;
    let task = cx.spawn(async move |this, cx| {
      while let Some(event) = events.next().await {
        if this.update(cx, |this, cx| this.host_event(event, cx)).is_err() {
          break;
        }
      }
    });
    Ok(Sharing { advertisement, host, requests: BTreeMap::new(), watching: BTreeMap::new(), _events: task })
  }

  /// Keep the lists of requests and watchers current.
  fn host_event(&mut self, event: HostEvent, cx: &mut Context<Self>) {
    let Some(sharing) = self.sharing.as_mut() else {
      return;
    };
    match event {
      HostEvent::Request { id, name, code } => {
        sharing.requests.insert(id, Request { name: name.into(), code: code.into() });
        // The person has to see the request even when the app is behind other windows.
        cx.activate(true);
      }
      HostEvent::Watching { id, name } => {
        sharing.watching.insert(id, name.into());
      }
      HostEvent::Left { id } => {
        sharing.requests.remove(&id);
        sharing.watching.remove(&id);
      }
      HostEvent::Failed(reason) => self.error = Some(reason.into()),
    }
    cx.notify();
  }

  /// Allow or refuse a request.
  fn answer(&mut self, id: u64, allow: bool, cx: &mut Context<Self>) {
    if let Some(sharing) = self.sharing.as_mut() {
      sharing.requests.remove(&id);
      sharing.host.answer(id, allow);
    }
    cx.notify();
  }

  /// One card for each open request.
  pub(crate) fn requests(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
    let Some(sharing) = &self.sharing else {
      return Vec::new();
    };
    sharing
      .requests
      .iter()
      .map(|(&id, request)| {
        div()
          .flex()
          .items_center()
          .justify_between()
          .gap_3()
          .m_3()
          .p_3()
          .border_1()
          .border_color(cx.theme().primary)
          .rounded_md()
          .child(
            div()
              .flex_1()
              .flex()
              .flex_col()
              .gap_1()
              .child(SharedString::from(format!("{} wants to see your screen", request.name)))
              .child(div().text_2xl().child(request.code.clone()))
              .child(div().text_sm().text_color(cx.theme().muted_foreground).child("Allow only if the other Mac shows the same code.")),
          )
          .child(Button::new(("deny", id)).label("Deny").on_click(cx.listener(move |this, _, _, cx| this.answer(id, false, cx))))
          .child(Button::new(("allow", id)).label("Allow").primary().on_click(cx.listener(move |this, _, _, cx| this.answer(id, true, cx))))
          .into_any_element()
      })
      .collect()
  }

  /// One line for each computer that is receiving the screen.
  pub(crate) fn watchers(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
    let Some(sharing) = &self.sharing else {
      return Vec::new();
    };
    sharing
      .watching
      .iter()
      .map(|(&id, name)| {
        div()
          .flex()
          .items_center()
          .justify_between()
          .gap_3()
          .px_3()
          .py_2()
          .bg(cx.theme().accent)
          .child(SharedString::from(format!("{name} is seeing your screen")))
          .child(Button::new(("stop", id)).label("Stop").danger().on_click(cx.listener(move |this, _, _, _| {
            if let Some(sharing) = &this.sharing {
              sharing.host.disconnect(id);
            }
          })))
          .into_any_element()
      })
      .collect()
  }
}
