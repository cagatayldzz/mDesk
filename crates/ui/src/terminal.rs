//! The Terminal tab: a shell on this Mac, or an SSH session to another Mac the person starts by hand.

use crate::{
  components::{card, page_header, row, tab_chip},
  home::Home,
  theme::colors,
};
use futures::StreamExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
  component::{
    button::{Button, ButtonVariants as _},
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle},
    h_flex,
    input::{Input, InputState},
    v_flex, ActiveTheme as _, Icon, Sizable as _,
  },
  *,
};
use std::{cell::Cell, rc::Rc};
use ws_terminal::{encode_key, explain_exit, Destination, Screen, Session, SessionEvent, Shade, Size};

/// The font of the terminal.
const FONT: &str = "Menlo";
/// The size of the terminal text, in points.
const FONT_SIZE: f32 = 13.0;
/// The line height as a multiple of the font size.
const LINE_HEIGHT: f32 = 1.3;
/// The size a session starts with, before the view has been measured.
const START_SIZE: Size = Size { columns: 80, lines: 24 };

/// Which of the two sessions a tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
  /// The shell of this Mac.
  ThisMac,
  /// The SSH session to another Mac.
  Remote,
}

/// A running session with what the view needs to draw it.
pub(crate) struct Running {
  /// The child process and its emulator.
  session: Session,
  /// The last copy of the screen.
  screen: Screen,
  /// Why the session is over, once it is.
  ended: Option<SharedString>,
  /// Follows the session's events.
  _events: Task<()>,
}

/// Everything the Terminal tab keeps.
pub(crate) struct Terminals {
  /// The session on this Mac.
  local: Option<Running>,
  /// The session on another Mac.
  remote: Option<Running>,
  /// The session being shown.
  pub(crate) place: Place,
  /// The account to connect as.
  user: Entity<InputState>,
  /// The name or address to connect to.
  host: Entity<InputState>,
  /// Keyboard input reaches the shown session through this.
  focus: FocusHandle,
  /// The size the view last measured, shared with the paint pass.
  measured: Rc<Cell<Option<Size>>>,
}

/// Creating the tab's state.
impl Terminals {
  /// Whether a shell or an SSH session is running.
  pub(crate) fn has_session(&self) -> bool {
    self.local.as_ref().is_some_and(|running| running.ended.is_none()) || self.remote.as_ref().is_some_and(|running| running.ended.is_none())
  }

  /// Empty fields and no sessions: nothing starts until the person asks.
  pub(crate) fn new(window: &mut Window, cx: &mut Context<Home>) -> Self {
    Self {
      local: None,
      remote: None,
      place: Place::ThisMac,
      user: cx.new(|cx| InputState::new(window, cx).placeholder("Account on the other Mac")),
      host: cx.new(|cx| InputState::new(window, cx).placeholder("Name or address, such as mac.local")),
      focus: cx.focus_handle(),
      measured: Rc::new(Cell::new(None)),
    }
  }

  /// The session slot of a place.
  fn slot(&mut self, place: Place) -> &mut Option<Running> {
    match place {
      Place::ThisMac => &mut self.local,
      Place::Remote => &mut self.remote,
    }
  }

  /// The running session of the place being shown.
  fn shown(&self) -> Option<&Running> {
    match self.place {
      Place::ThisMac => self.local.as_ref(),
      Place::Remote => self.remote.as_ref(),
    }
  }
}

/// Starting, feeding and ending sessions.
impl Home {
  /// Starts a session after an explicit action. Starting again replaces one that ended.
  pub(crate) fn start_terminal(&mut self, place: Place, destination: Destination, window: &mut Window, cx: &mut Context<Self>) {
    let size = self.terminals.measured.get().unwrap_or(START_SIZE);
    match Session::start(destination, size) {
      Ok((session, mut events)) => {
        let task = cx.spawn(async move |this, cx| {
          while let Some(event) = events.next().await {
            // Output arrives in bursts, so what is already waiting is handled together with one redraw.
            let mut batch = vec![event];
            while let Ok(more) = events.try_recv() {
              batch.push(more);
            }
            if this.update(cx, |this, cx| this.terminal_events(place, batch, cx)).is_err() {
              break;
            }
          }
        });
        *self.terminals.slot(place) = Some(Running { session, screen: Screen::default(), ended: None, _events: task });
        self.terminals.place = place;
        self.error = None;
        self.terminals.focus.focus(window, cx);
      }
      Err(error) => self.error = Some(format!("Could not start the terminal: {error}").into()),
    }
    cx.notify();
  }

  /// Starts the SSH session from the two fields.
  fn connect_remote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let user = self.terminals.user.read(cx).value().to_string();
    let host = self.terminals.host.read(cx).value().to_string();
    match Destination::remote(&user, &host) {
      Ok(destination) => self.start_terminal(Place::Remote, destination, window, cx),
      Err(error) => {
        self.error = Some(error.to_string().into());
        cx.notify();
      }
    }
  }

  /// Applies what a session reported.
  fn terminal_events(&mut self, place: Place, events: Vec<SessionEvent>, cx: &mut Context<Self>) {
    let Some(running) = self.terminals.slot(place).as_mut() else {
      return;
    };
    for event in events {
      match event {
        SessionEvent::Changed | SessionEvent::Title(_) => {}
        SessionEvent::Ended(code) => {
          let screen_text = running.session.screen().text();
          let destination = running.session.destination();
          // A connection problem gets its own sentence. A shell that was left needs none beyond the fact.
          let reason = explain_exit(destination, code, &screen_text).unwrap_or_else(|| match destination {
            Destination::ThisMac => "The shell ended.".to_owned(),
            Destination::Remote { host, .. } => format!("The session on {host} ended."),
          });
          running.ended = Some(reason.into());
        }
      }
    }
    running.screen = running.session.screen();
    cx.notify();
  }

  /// Closes a session and the shell or connection behind it.
  fn close_terminal(&mut self, place: Place, cx: &mut Context<Self>) {
    *self.terminals.slot(place) = None;
    cx.notify();
  }

  /// Sends a key press to the session that is shown, and to no other.
  fn terminal_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
    let keystroke = &event.keystroke;
    // Commands of the app (quit, close, settings) keep working while the terminal has the keyboard.
    if keystroke.modifiers.platform {
      return;
    }
    let Some(running) = self.terminals.shown().filter(|running| running.ended.is_none()) else {
      return;
    };
    let modifiers = keystroke.modifiers;
    let bytes = encode_key(&keystroke.key, keystroke.key_char.as_deref(), modifiers.control, modifiers.alt, running.session.application_cursor());
    if let Some(bytes) = bytes {
      running.session.write(bytes);
      // The terminal consumes the key, so focus does not move on with Tab.
      cx.stop_propagation();
    }
  }

  /// Remembers the size that fits the view and tells the sessions.
  fn fit_terminal(&mut self, size: Size) {
    if self.terminals.measured.replace(Some(size)) == Some(size) {
      return;
    }
    for running in [&mut self.terminals.local, &mut self.terminals.remote].into_iter().flatten() {
      running.session.resize(size);
    }
  }

  /// The Terminal area: a strip of tabs over the screen of the chosen one, filling the window as in a code editor.
  pub(crate) fn terminal_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let place = self.terminals.place;
    // One tab for each place. A running session shows its destination in its tab and a cross that ends it.
    let tab = |place_of_tab: Place, icon: &'static str, idle: &'static str, cx: &mut Context<Self>| {
      let running = match place_of_tab {
        Place::ThisMac => self.terminals.local.as_ref(),
        Place::Remote => self.terminals.remote.as_ref(),
      };
      let label = running.map(|running| running.session.destination().label()).unwrap_or_else(|| idle.to_owned());
      let id = if place_of_tab == Place::ThisMac { "terminal-tab-local" } else { "terminal-tab-remote" };
      tab_chip(id, icon, label, place == place_of_tab, &palette)
        .on_click(cx.listener(move |this, _, _, cx| {
          this.terminals.place = place_of_tab;
          cx.notify();
        }))
        .when(running.is_some(), |chip| {
          chip.child(
            Button::new(if place_of_tab == Place::ThisMac { "terminal-close-local" } else { "terminal-close-remote" })
              .ghost()
              .xsmall()
              .icon(Icon::empty().path("icons/x.svg"))
              .tooltip(if place_of_tab == Place::Remote { "Disconnect" } else { "Close shell" })
              .on_click(cx.listener(move |this, _, _, cx| this.close_terminal(place_of_tab, cx))),
          )
        })
    };
    let strip = h_flex()
      .flex_none()
      .h_10()
      .px_2()
      .gap_1()
      .items_center()
      .border_b_1()
      .border_color(palette.border)
      .child(tab(Place::ThisMac, "icons/square-terminal.svg", "This Mac", cx))
      .child(tab(Place::Remote, "icons/network.svg", "Another Mac", cx));
    let body = match (self.terminals.shown(), place) {
      (Some(running), _) => self.terminal_view(place, running, window, cx),
      (None, Place::ThisMac) => Empty::new()
        .flex_1()
        .header(
          EmptyHeader::new()
            .title(EmptyTitle::new().child("A shell on this Mac"))
            .description(EmptyDescription::new().child("Runs your own shell here, without a network connection.")),
        )
        .child(
          Button::new("start-local")
            .label("Open shell")
            .primary()
            .on_click(cx.listener(|this, _, window, cx| this.start_terminal(Place::ThisMac, Destination::ThisMac, window, cx))),
        )
        .into_any_element(),
      (None, Place::Remote) => self.remote_form(cx),
    };
    v_flex().flex_1().min_h_0().text_color(palette.text).child(strip).child(body).into_any_element()
  }

  /// The fields for an SSH session. Nothing is remembered or filled in.
  fn remote_form(&self, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let connect =
      Button::new("connect-remote").label("Connect").primary().on_click(cx.listener(|this, _, window, cx| this.connect_remote(window, cx)));
    div()
      .id("remote-form")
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
            "Another Mac",
            "Open a shell on a Mac you can sign in to. Standard SSH checks the other Mac's identity and asks for the password or key.",
            &palette,
          ))
          .child(card(
            &palette,
            vec![
              row("Account", "The user name on the other Mac", div().w_64().child(Input::new(&self.terminals.user)), &palette),
              row("Address", "Remote Login must be on there", div().w_64().child(Input::new(&self.terminals.host)), &palette),
              row("Login", "SSH asks for the password or key itself; nothing is stored", connect, &palette),
            ],
          )),
      )
      .into_any_element()
  }

  /// A session with its label, its close button and its screen.
  fn terminal_view(&self, place: Place, running: &Running, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
    let palette = colors(cx);
    let theme = cx.theme().clone();
    let text_font = font(FONT);
    let font_size = px(FONT_SIZE);
    let line_height = px(FONT_SIZE * LINE_HEIGHT);
    // The width of one character decides how many fit in a line.
    let font_id = window.text_system().resolve_font(&text_font);
    let cell_width = window.text_system().advance(font_id, font_size, 'm').map(|advance| advance.width).unwrap_or(px(8.));
    let measured = self.terminals.measured.clone();
    let home = cx.entity();
    // The measuring layer covers the screen and reports how many characters fit, once the layout is known.
    let measure = canvas(
      move |bounds, _, _| bounds,
      move |_, bounds, _, cx| {
        let columns = (bounds.size.width / cell_width).floor() as u16;
        let lines = (bounds.size.height / line_height).floor() as u16;
        if columns > 0 && lines > 0 && measured.get() != Some(Size { columns, lines }) {
          home.update(cx, |this, _| this.fit_terminal(Size { columns, lines }));
        }
      },
    )
    .absolute()
    .size_full();
    let lines = running.screen.lines.iter().map(|line| {
      h_flex().h(line_height).flex_none().children(line.iter().map(|run| {
        let foreground = shade(run.foreground).unwrap_or(theme.foreground);
        div()
          .flex_none()
          .whitespace_nowrap()
          .text_color(foreground)
          .when_some(shade(run.background), |this, color| this.bg(color))
          .when(run.bold, |this| this.font_weight(FontWeight::BOLD))
          .when(run.underline, |this| this.underline())
          .child(run.text.clone())
      }))
    });
    let ended = running.ended.clone().map(|reason| {
      h_flex().gap_3().items_center().child(div().flex_1().text_color(palette.danger).child(reason)).child(
        Button::new("restart-terminal").label("Start again").small().on_click(cx.listener(move |this, _, window, cx| {
          let destination = match this.terminals.slot(place).as_ref().map(|running| running.session.destination().clone()) {
            Some(destination) => destination,
            None => return,
          };
          this.start_terminal(place, destination, window, cx);
        })),
      )
    });
    v_flex()
      .flex_1()
      .min_h_0()
      .children(ended.map(|banner| div().flex_none().px_3().py_2().border_b_1().border_color(palette.border).child(banner)))
      .child(
        div()
          .id("terminal-screen")
          .relative()
          .flex_1()
          .min_h_0()
          .overflow_hidden()
          .bg(theme.background)
          .p_2()
          .font_family(FONT)
          .text_size(font_size)
          .track_focus(&self.terminals.focus)
          .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.terminals.focus.focus(window, cx)))
          .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.terminal_key(event, cx)))
          .child(measure)
          .child(v_flex().children(lines)),
      )
      .into_any_element()
  }
}

/// The interface color for a terminal color; `None` leaves the surface or the text as it is.
fn shade(shade: Shade) -> Option<Hsla> {
  match shade {
    Shade::Default => None,
    Shade::Rgb(r, g, b) => Some(rgb((r as u32) << 16 | (g as u32) << 8 | b as u32).into()),
  }
}
