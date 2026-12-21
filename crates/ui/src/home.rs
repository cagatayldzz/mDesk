//! The window: this Mac's sharing switch, the computers in sight and, while connected, the other screen.

use crate::{
  components::{card, heading, row},
  preferences::Preferences,
  settings::Page,
  sharing::Sharing,
  terminal::Terminals,
  theme::{self, colors},
  updates::{AppUpdate, UPDATES_ENABLED},
  viewing::Viewing,
  Disconnect, OpenSettings,
};
use futures::StreamExt as _;
use gpui_kit::{
  component::{
    button::{Button, ButtonVariants as _},
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle},
    h_flex,
    switch::Switch,
    tab::{Tab, TabBar},
    ActiveTheme as _, Icon, Sizable as _, TitleBar,
  },
  *,
};
use std::{collections::BTreeMap, path::PathBuf};
use ws_link::{Network, Peer, PeerEvent};

/// The two areas of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Area {
  /// Showing this screen and viewing others. The default.
  ScreenSharing,
  /// Shells on this Mac and on other Macs.
  Terminal,
}

/// The state of the window.
pub struct Home {
  /// The area that is showing. Switching it never starts or stops a sharing or viewing session.
  pub(crate) area: Area,
  /// The Terminal area's sessions.
  pub(crate) terminals: Terminals,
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
  /// Where the choices are stored.
  pub(crate) data_dir: PathBuf,
  /// What the person chose in Settings.
  pub(crate) preferences: Preferences,
  /// The page of Settings that is showing.
  pub(crate) settings: Option<Page>,
  /// Where the app's own update is.
  pub(crate) update: AppUpdate,
  /// The running update check or download.
  pub(crate) _updating: Option<Task<()>>,
  /// Follows the macOS appearance.
  _appearance: Subscription,
}

/// Creating the window's view and following the network.
impl Home {
  /// Start discovery. Nothing is shared until the person switches it on, now or with the launch setting.
  pub fn new(name: String, data_dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
    let focus = cx.focus_handle();
    focus.focus(window, cx);
    let preferences = Preferences::load(&data_dir);
    theme::apply(preferences.theme, window, cx);
    let appearance = cx.observe_window_appearance(window, |this, window, cx| theme::apply(this.preferences.theme, window, cx));
    let terminals = Terminals::new(window, cx);
    let mut home = Self {
      area: Area::ScreenSharing,
      terminals,
      name: name.into(),
      network: None,
      peers: BTreeMap::new(),
      sharing: None,
      viewing: None,
      error: None,
      focus,
      _browsing: None,
      data_dir,
      preferences,
      settings: None,
      update: AppUpdate::Idle,
      _updating: None,
      _appearance: appearance,
    };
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
    if home.preferences.share_on_launch {
      home.set_sharing(true, cx);
    }
    if UPDATES_ENABLED && home.preferences.check_updates {
      home.check_update(cx);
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
    let palette = colors(cx);
    let rows = peers
      .into_iter()
      .map(|peer| {
        let target = peer.clone();
        let view = Button::new(SharedString::from(format!("view-{}", peer.key)))
          .label("View screen")
          .primary()
          .small()
          .on_click(cx.listener(move |this, _, _, cx| this.view(target.clone(), cx)));
        row(peer.name.clone(), "Sharing its screen", view, &palette)
      })
      .collect();
    card(&palette, rows).into_any_element()
  }

  /// The page shown while not connected.
  fn start_page(&self, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let share = Switch::new("share").checked(self.sharing.is_some()).on_click(cx.listener(|this, share: &bool, _, cx| this.set_sharing(*share, cx)));
    let status = if self.sharing.is_some() { "Other Macs can ask to see this screen" } else { "Screen sharing is off" };
    div()
      .flex_1()
      .flex()
      .flex_col()
      .gap_3()
      .p_5()
      .child(heading("This Mac", &palette))
      .child(card(&palette, vec![row(self.name.clone(), status, share, &palette)]))
      .child(heading("Nearby Macs", &palette))
      .child(self.computers(cx))
      .into_any_element()
  }

  /// Opens the Terminal tab. Sharing and viewing carry on unchanged.
  pub fn show_terminal(&mut self, cx: &mut Context<Self>) {
    self.area = Area::Terminal;
    cx.notify();
  }

  /// The tabs, with a note that stays visible while the screen is shared or another screen is viewed.
  fn area_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let palette = colors(cx);
    let selected = match self.area {
      Area::ScreenSharing => 0,
      Area::Terminal => 1,
    };
    // Sharing and viewing go on while the Terminal tab is open, so the person is told here.
    let activity = match (&self.sharing, &self.viewing) {
      (Some(_), Some(_)) => Some("Sharing this screen · viewing another"),
      (Some(_), None) => Some("Sharing this screen"),
      (None, Some(_)) => Some("Viewing another screen"),
      (None, None) => None,
    };
    h_flex()
      .items_center()
      .justify_between()
      .gap_3()
      .px_3()
      .pt_2()
      .child(
        TabBar::new("areas")
          .selected_index(selected)
          .on_click(cx.listener(|this, index: &usize, _, cx| {
            // Only the view changes; nothing is started or stopped by switching.
            this.area = if *index == 0 { Area::ScreenSharing } else { Area::Terminal };
            cx.notify();
          }))
          .child(Tab::new().label("Screen Sharing"))
          .child(Tab::new().label("Terminal")),
      )
      .children(activity.map(|text| div().text_sm().text_color(palette.success).child(text)))
  }

  /// The band at the top of the window: the name, a found update and the way into Settings.
  fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let update = matches!(self.update, AppUpdate::Available(_) | AppUpdate::Ready(..)).then(|| {
      Button::new("title-update")
        .label("Update available")
        .small()
        .primary()
        .on_click(cx.listener(|this, _, _, cx| this.open_settings(Page::About, cx)))
    });
    TitleBar::new().child(
      h_flex()
        .size_full()
        .items_center()
        .gap_2()
        .pr_3()
        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(ws_product::NAME))
        .child(div().flex_1())
        .children(update)
        .child(
          Button::new("title-settings")
            .ghost()
            .small()
            .icon(Icon::empty().path("icons/settings.svg"))
            .tooltip("Settings (⌘,)")
            .on_click(cx.listener(|this, _, _, cx| this.open_settings(Page::General, cx))),
        ),
    )
  }
}

/// Drawing the window.
impl Render for Home {
  /// Requests and watchers stay on top, whatever else is shown.
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let body = match (self.settings, self.area) {
      (Some(page), _) => self.settings_page(page, cx),
      (None, Area::Terminal) => self.terminal_page(window, cx),
      (None, Area::ScreenSharing) if self.viewing.is_some() => self.viewing_page(cx),
      (None, Area::ScreenSharing) => self.start_page(cx),
    };
    // The tabs stay out of Settings, which replaces the whole body.
    let tabs = self.settings.is_none().then(|| self.area_tabs(cx));
    div()
      .track_focus(&self.focus)
      // Closing leaves Settings first, so that it does not end a connection that is out of sight.
      .on_action(cx.listener(|this, _: &Disconnect, _, cx| match this.settings {
        Some(_) => this.close_settings(cx),
        None => this.disconnect(cx),
      }))
      .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.open_settings(Page::General, cx)))
      .size_full()
      .flex()
      .flex_col()
      .bg(cx.theme().background)
      .text_color(cx.theme().foreground)
      .child(self.title_bar(cx))
      .children(tabs)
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
