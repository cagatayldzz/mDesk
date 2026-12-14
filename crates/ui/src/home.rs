//! The window: this Mac's sharing switch, the computers in sight and, while connected, the other screen.

use crate::{sharing::Sharing, viewing::Viewing, Disconnect};
use futures::StreamExt as _;
use gpui_kit::{
  component::{
    button::{Button, ButtonVariants as _},
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle},
    switch::Switch,
    ActiveTheme as _,
  },
  *,
};
use std::collections::BTreeMap;
use ws_link::{Network, Peer, PeerEvent};

/// The state of the window.
pub struct Home {
  /// The name this computer shows to others.
  pub(crate) name: SharedString,
  /// Discovery; `None` when it could not start.
  pub(crate) network: Option<Network>,
  /// The computers that share their screen, by service name.
  peers: BTreeMap<String, Peer>,
  /// Present while this screen is shared.
  pub(crate) sharing: Option<Sharing>,
  /// Present while connected to another computer.
  pub(crate) viewing: Option<Viewing>,
  /// The last thing that went wrong.
  pub(crate) error: Option<SharedString>,
  /// Keyboard commands reach the window through this.
  pub(crate) focus: FocusHandle,
  /// Follows the computers coming and going.
  _browsing: Option<Task<()>>,
}

/// Creating the window's view and following the network.
impl Home {
  /// Start discovery. Nothing is shared until the person switches it on.
  pub fn new(name: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
    let focus = cx.focus_handle();
    focus.focus(window, cx);
    let mut home =
      Self { name: name.into(), network: None, peers: BTreeMap::new(), sharing: None, viewing: None, error: None, focus, _browsing: None };
    match Network::new().and_then(|network| network.browse().map(|events| (network, events))) {
      Ok((network, mut events)) => {
        home.network = Some(network);
        home._browsing = Some(cx.spawn(async move |this, cx| {
          while let Some(event) = events.next().await {
            let updated = this.update(cx, |this, cx| {
              match event {
                PeerEvent::Found(peer) => this.peers.insert(peer.key.clone(), peer),
                PeerEvent::Lost(key) => this.peers.remove(&key),
              };
              cx.notify();
            });
            if updated.is_err() {
              break;
            }
          }
        }));
      }
      Err(error) => home.error = Some(error.to_string().into()),
    }
    home
  }

  /// The list of the other computers that can be viewed.
  fn computers(&self, cx: &mut Context<Self>) -> AnyElement {
    let own = self.sharing.as_ref().map(Sharing::id);
    let peers: Vec<&Peer> = self.peers.values().filter(|peer| Some(peer.id.as_str()) != own).collect();
    if peers.is_empty() {
      return Empty::new()
        .flex_1()
        .header(
          EmptyHeader::new()
            .title(EmptyTitle::new().child("No other Mac is sharing"))
            .description(EmptyDescription::new().child("Open the app on the other Mac, on the same Wi-Fi, and switch sharing on there.")),
        )
        .into_any_element();
    }
    div()
      .flex()
      .flex_col()
      .gap_2()
      .children(peers.into_iter().map(|peer| {
        let target = peer.clone();
        div()
          .flex()
          .items_center()
          .justify_between()
          .gap_3()
          .p_3()
          .border_1()
          .border_color(cx.theme().border)
          .rounded_md()
          .child(div().child(SharedString::from(peer.name.clone())))
          .child(
            Button::new(SharedString::from(format!("view-{}", peer.key)))
              .label("View screen")
              .primary()
              .on_click(cx.listener(move |this, _, _, cx| this.view(target.clone(), cx))),
          )
      }))
      .into_any_element()
  }

  /// The page shown while not connected.
  fn start_page(&self, cx: &mut Context<Self>) -> AnyElement {
    let heading = |text: &'static str| div().text_sm().text_color(cx.theme().muted_foreground).child(text);
    div()
      .flex_1()
      .flex()
      .flex_col()
      .gap_3()
      .p_5()
      .child(heading("This Mac"))
      .child(
        div().flex().items_center().justify_between().gap_3().child(div().child(self.name.clone())).child(
          Switch::new("share")
            .label("Share my screen")
            .checked(self.sharing.is_some())
            .on_click(cx.listener(|this, share: &bool, _, cx| this.set_sharing(*share, cx))),
        ),
      )
      .child(heading("Nearby Macs"))
      .child(self.computers(cx))
      .into_any_element()
  }
}

/// Drawing the window.
impl Render for Home {
  /// Requests and watchers stay on top, whatever else is shown.
  fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let body = if self.viewing.is_some() { self.viewing_page(cx) } else { self.start_page(cx) };
    div()
      .track_focus(&self.focus)
      .on_action(cx.listener(|this, _: &Disconnect, _, cx| this.disconnect(cx)))
      .size_full()
      .flex()
      .flex_col()
      .bg(cx.theme().background)
      .text_color(cx.theme().foreground)
      .children(self.requests(cx))
      .children(self.watchers(cx))
      .children(self.error.clone().map(|error| {
        div().flex().items_center().justify_between().gap_3().p_3().text_color(cx.theme().danger).child(div().flex_1().child(error)).child(
          Button::new("dismiss-error").label("Dismiss").ghost().on_click(cx.listener(|this, _, _, cx| {
            this.error = None;
            cx.notify();
          })),
        )
      }))
      .child(body)
  }
}
