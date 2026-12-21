//! The window: this Mac's sharing switch, the computers in sight and, while connected, the other screen.

use crate::{
  browser::{Browsers, Workspace},
  components::{card, heading, page_header, rail_tab, row},
  preferences::Preferences,
  settings::Page,
  sharing::{Access, Sharing},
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
    h_flex,
    switch::Switch,
    v_flex, ActiveTheme as _, Sizable as _, TitleBar,
  },
  *,
};
use std::{collections::BTreeMap, path::PathBuf};
use ws_link::{Network, Peer, PeerEvent};

/// Height of the top band: the window buttons and the notes beside them.
pub const TOOLBAR_HEIGHT: Pixels = px(48.);

/// The space the band leaves at its left for the window buttons; what is placed in the band starts after it.
const TITLE_BAR_INSET: Pixels = px(96.);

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
  /// What macOS said about seeing the screen, when sharing was last switched on.
  pub(crate) access: Access,
  /// The running permission question.
  pub(crate) _access_check: Option<Task<()>>,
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
  /// When the last check finished.
  pub(crate) update_checked: Option<std::time::SystemTime>,
  /// The running update check or download.
  pub(crate) _updating: Option<Task<()>>,
  /// Asks again every few hours while the app is open.
  pub(crate) _rechecking: Option<Task<()>>,
  /// The browser tabs' plumbing.
  pub(crate) browsers: Browsers,
  /// Browser tabs on the Mac that is sharing its screen.
  pub(crate) local_browser: Workspace,
  /// Retains the message composer and its Enter handler.
  pub(crate) chat: crate::chat::Composer,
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
    let browsers = Browsers::new(window, cx);
    let chat = crate::chat::Composer::new(window, cx);
    let mut home = Self {
      area: Area::ScreenSharing,
      terminals,
      name: name.into(),
      network: None,
      peers: BTreeMap::new(),
      access: Access::Unknown,
      _access_check: None,
      sharing: None,
      viewing: None,
      error: None,
      focus,
      _browsing: None,
      data_dir,
      preferences,
      settings: None,
      update: AppUpdate::Idle,
      update_checked: None,
      _updating: None,
      _rechecking: None,
      browsers,
      local_browser: Workspace::default(),
      chat,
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
    if UPDATES_ENABLED {
      // The installer undid an update that did not start: the person is told once, at the next launch.
      if let Some(version) = ws_updater::failed_version(&ws_updater::launch_marker()) {
        home.error = Some(format!("Version {version} did not start, so the previous version was put back. It will not be offered again.").into());
      }
      if home.preferences.check_updates {
        home.check_update(cx);
      }
      home.watch_for_updates(cx);
    }
    home
  }

  /// The list of the other computers that can be viewed.
  fn computers(&self, cx: &mut Context<Self>) -> AnyElement {
    let own = self.sharing.as_ref().map(Sharing::id);
    let peers: Vec<&Peer> = self.peers.values().filter(|peer| Some(peer.id.as_str()) != own).collect();
    if peers.is_empty() {
      return self.connection_guide(cx);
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
          .on_click(cx.listener(move |this, _, window, cx| this.view(target.clone(), window, cx)));
        row(peer.name.clone(), "Sharing its screen · you can look, not control", view, &palette)
      })
      .collect();
    card(&palette, rows).into_any_element()
  }

  /// What to do when no other Mac shows up: the steps, in the order that usually fixes it, each with its button.
  fn connection_guide(&self, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let releases = ws_updater::repository_slug().map(|slug| format!("https://github.com/{slug}/releases/latest"));
    let install = match releases {
      Some(address) => {
        Button::new("guide-install").label("Open downloads").small().outline().on_click(move |_, _, cx| cx.open_url(&address)).into_any_element()
      }
      None => div().into_any_element(),
    };
    let network = Button::new("guide-network")
      .label("Local Network settings")
      .small()
      .outline()
      .on_click(|_, _, cx| cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_LocalNetwork"));
    let note = |text: &'static str| div().text_sm().text_color(palette.text_secondary).child(text);
    v_flex()
      .w_full()
      .gap_3()
      .child(card(
        &palette,
        vec![
          row("1. Install on the other Mac", "Download the app there and open it. Both Macs need the same version or newer.", install, &palette),
          row(
            "2. Join the same network",
            "Both Macs must be on the same Wi-Fi or network. A guest network or VPN can hide them from each other.",
            note("Wi-Fi").into_any_element(),
            &palette,
          ),
          row(
            "3. Switch sharing on there",
            "On the other Mac, turn on “Screen sharing”. This Mac then lists it here.",
            note("Other Mac").into_any_element(),
            &palette,
          ),
          row(
            "4. Allow the local network",
            "If macOS never asked, or you said no, allow the app under Privacy & Security → Local Network, then reopen it.",
            network,
            &palette,
          ),
        ],
      ))
      .child(note("This list updates by itself. It looks for Macs all the time while the app is open."))
      .into_any_element()
  }

  /// The permission and the state of sharing as one line under this Mac's name.
  fn sharing_status(&self) -> SharedString {
    match (&self.access, &self.sharing) {
      (Access::Checking, _) => "Asking macOS for screen recording permission…".into(),
      (_, Some(_)) => format!("Visible to other Macs as “{}”. Each viewer needs your approval.", self.name).into(),
      (Access::Blocked(_), None) => "Not shared: macOS did not allow screen recording".into(),
      _ => "Screen sharing is off".into(),
    }
  }

  /// Shown when macOS refused the screen: what happened and the way to fix it.
  fn access_blocked(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
    let Access::Blocked(reason) = &self.access else {
      return None;
    };
    let palette = colors(cx);
    let open = Button::new("open-screen-recording")
      .label("Open System Settings")
      .small()
      .primary()
      .on_click(|_, _, cx| cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"));
    let again = Button::new("retry-access").label("Try again").small().outline().on_click(cx.listener(|this, _, _, cx| this.set_sharing(true, cx)));
    Some(
      v_flex()
        .w_full()
        .gap_2()
        .p_4()
        .rounded_md()
        .border_1()
        .border_color(palette.danger)
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(palette.danger).child("This Mac cannot share its screen yet"))
        .child(div().text_sm().text_color(palette.text_secondary).child(reason.clone()))
        .child(
          div()
            .text_sm()
            .text_color(palette.text_secondary)
            .child("After allowing it, quit and reopen the app: macOS only applies the permission to a new launch."),
        )
        .child(h_flex().gap_2().child(open).child(again))
        .into_any_element(),
    )
  }

  /// The page shown while not connected: a title, this Mac's switch and the computers in sight.
  pub(crate) fn start_page(&self, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let share = Switch::new("share")
      .checked(self.sharing.is_some() || matches!(self.access, Access::Checking))
      .on_click(cx.listener(|this, share: &bool, _, cx| this.set_sharing(*share, cx)));
    // The page scrolls as a whole, so a long list of computers never pushes the heading away.
    div()
      .id("screen-sharing-page")
      .flex_1()
      .min_h_0()
      .overflow_y_scroll()
      .child(
        v_flex()
          .w_full()
          .max_w(rems(48.))
          .gap_4()
          .px_8()
          .py_6()
          .child(page_header(
            "Screen Sharing",
            "Show this Mac's screen to another Mac, or look at the screen of a Mac nearby. Viewing is look-only: nobody can control the other Mac.",
            &palette,
          ))
          .child(heading("This Mac", &palette))
          .child(card(&palette, vec![row(self.name.clone(), self.sharing_status(), share, &palette)]))
          .children(self.access_blocked(cx))
          .child(heading("Nearby Macs", &palette))
          .child(self.computers(cx)),
      )
      .into_any_element()
  }

  /// Opens the Terminal tab. Sharing and viewing carry on unchanged.
  pub fn show_terminal(&mut self, cx: &mut Context<Self>) {
    self.area = Area::Terminal;
    cx.notify();
  }

  /// The rail on the left: the two areas at the top, Settings at the bottom. Choosing an area leaves Settings but never starts or stops
  /// a sharing or viewing session.
  fn rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
    let palette = colors(cx);
    let in_settings = self.settings.is_some();
    let area = self.area;
    v_flex()
      .h_full()
      .flex_none()
      .w(rems(3.5))
      .items_center()
      .py_2()
      .gap_2()
      .bg(palette.surface_alt)
      .border_r_1()
      .border_color(palette.border)
      .child(rail_tab("rail-screen-sharing", "icons/monitor.svg", "Screen Sharing", !in_settings && area == Area::ScreenSharing, &palette, {
        let this = cx.entity();
        move |_, _, cx| {
          this.update(cx, |this, cx| {
            this.settings = None;
            this.area = Area::ScreenSharing;
            cx.notify();
          })
        }
      }))
      .child(rail_tab("rail-terminal", "icons/square-terminal.svg", "Terminal", !in_settings && area == Area::Terminal, &palette, {
        let this = cx.entity();
        move |_, _, cx| {
          this.update(cx, |this, cx| {
            this.settings = None;
            this.area = Area::Terminal;
            cx.notify();
          })
        }
      }))
      .child(div().flex_1())
      .child(rail_tab("rail-settings", "icons/settings.svg", "Settings (⌘,)", in_settings, &palette, {
        let this = cx.entity();
        move |_, _, cx| {
          this.update(cx, |this, cx| {
            // The button opens Settings and, while they are open, leaves them again.
            if in_settings {
              this.close_settings(cx);
            } else {
              this.open_settings(Page::General, cx);
            }
          })
        }
      }))
  }

  /// A note that stays visible while the screen is shared or another screen is viewed, whichever area is open.
  fn activity_note(&self) -> Option<&'static str> {
    match (&self.sharing, &self.viewing) {
      (Some(_), Some(_)) => Some("Sharing this screen · viewing another"),
      (Some(_), None) => Some("Sharing this screen"),
      (None, Some(_)) => Some("Viewing another screen"),
      (None, None) => None,
    }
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
    let palette = colors(cx);
    let note = self.activity_note();
    TitleBar::new().h(TOOLBAR_HEIGHT).pl(TITLE_BAR_INSET).bg(palette.rail).border_b_1().border_color(palette.border).child(
      h_flex()
        .size_full()
        .items_center()
        .gap_3()
        .pr_3()
        .children(note.map(|text| div().text_sm().text_color(palette.success).child(text)))
        .child(div().flex_1())
        .children(update),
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
      (None, Area::ScreenSharing) if self.sharing.is_some() => self.sharing_page(cx),
      (None, Area::ScreenSharing) => self.start_page(cx),
    };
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
      .child(
        h_flex().flex_1().min_h_0().items_stretch().child(self.rail(cx)).child(
          v_flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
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
            .child(
              h_flex()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .child(div().flex_1().min_w_0().min_h_0().flex().flex_col().child(body))
                .children((self.settings.is_none() && self.area == Area::ScreenSharing).then(|| self.chat_panel(cx)).flatten()),
            ),
        ),
      )
  }
}
