//! One running terminal: a child process on a pseudo terminal and the emulator that reads its output.

use crate::{destination::Destination, screen::Screen};
use alacritty_terminal::{
  event::{Event, EventListener, WindowSize},
  event_loop::{EventLoop, Msg, Notifier},
  grid::Dimensions,
  sync::FairMutex,
  term::{Config, Term, TermMode},
  tty::{self, Options, Shell},
};
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use std::{collections::HashMap, io, sync::Arc};

/// The system SSH client. The full path keeps a program earlier on `PATH` from standing in for it.
const SSH: &str = "/usr/bin/ssh";

/// The size of the terminal in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
  /// Characters per line.
  pub columns: u16,
  /// Lines on the screen.
  pub lines: u16,
}

/// Lets the emulator report its size and nothing else.
impl Dimensions for Size {
  /// The lines the emulator keeps, which is the screen alone here.
  fn total_lines(&self) -> usize {
    self.lines as usize
  }

  /// The lines shown.
  fn screen_lines(&self) -> usize {
    self.lines as usize
  }

  /// The characters per line.
  fn columns(&self) -> usize {
    self.columns as usize
  }
}

/// A change the interface has to react to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
  /// The screen has new content.
  Changed,
  /// The program set a title.
  Title(String),
  /// The program ended, with its exit code when it had one.
  Ended(Option<i32>),
}

/// Forwards what the emulator reports to the session's owner and answers the queries that need an answer.
#[derive(Clone)]
struct Proxy {
  /// Where interface events go.
  events: UnboundedSender<SessionEvent>,
  /// Where answers to the program's questions go; set once the loop exists.
  answers: Arc<FairMutex<Option<Notifier>>>,
}

/// Translating the emulator's events.
impl EventListener for Proxy {
  /// Passes on what the interface shows and writes back what the program asked to be told.
  fn send_event(&self, event: Event) {
    use alacritty_terminal::event::Notify as _;
    // A closed receiver only means the interface has gone, so failures to send are ignored.
    match event {
      Event::Wakeup => {
        let _ = self.events.unbounded_send(SessionEvent::Changed);
      }
      Event::Title(title) => {
        let _ = self.events.unbounded_send(SessionEvent::Title(title));
      }
      Event::ChildExit(status) => {
        let _ = self.events.unbounded_send(SessionEvent::Ended(status.code()));
      }
      // Device queries (cursor position, attributes) are answered through the same pipe the keyboard uses.
      Event::PtyWrite(text) => {
        if let Some(notifier) = self.answers.lock().as_ref() {
          notifier.notify(text.into_bytes());
        }
      }
      // The clipboard and colors are not exposed to programs.
      _ => {}
    }
  }
}

/// A running terminal.
pub struct Session {
  /// Where the commands run.
  destination: Destination,
  /// The emulator state, shared with the thread that reads the pseudo terminal.
  term: Arc<FairMutex<Term<Proxy>>>,
  /// Sends input and size changes to the pseudo terminal.
  notifier: Notifier,
  /// The last size given to the pseudo terminal.
  size: Size,
}

/// Starting and using a session.
impl Session {
  /// Starts a shell on this Mac or an SSH connection, and returns the session with the events it will produce.
  pub fn start(destination: Destination, size: Size) -> io::Result<(Self, UnboundedReceiver<SessionEvent>)> {
    let (sender, receiver) = unbounded();
    let proxy = Proxy { events: sender, answers: Arc::new(FairMutex::new(None)) };
    let term = Arc::new(FairMutex::new(Term::new(Config::default(), &size, proxy.clone())));
    let pty = tty::new(&options(&destination), window_size(size), 0)?;
    let event_loop = EventLoop::new(term.clone(), proxy.clone(), pty, false, false)?;
    let notifier = Notifier(event_loop.channel());
    *proxy.answers.lock() = Some(Notifier(event_loop.channel()));
    // The loop runs on its own thread until the notifier shuts it down or the child exits.
    event_loop.spawn();
    Ok((Self { destination, term, notifier, size }, receiver))
  }

  /// Where this session's commands run.
  pub fn destination(&self) -> &Destination {
    &self.destination
  }

  /// Sends typed bytes to the program.
  pub fn write(&self, bytes: Vec<u8>) {
    // A loop that already ended has no one left to read the input.
    let _ = self.notifier.0.send(Msg::Input(bytes.into()));
  }

  /// Asks the program to stop what it is doing, as Ctrl+C does.
  pub fn interrupt(&self) {
    self.write(vec![0x03]);
  }

  /// Whether arrow keys should use the program's application form.
  pub fn application_cursor(&self) -> bool {
    self.term.lock().mode().contains(TermMode::APP_CURSOR)
  }

  /// Changes the size of the screen and tells the program, unless the size is the same.
  pub fn resize(&mut self, size: Size) {
    if size == self.size || size.columns == 0 || size.lines == 0 {
      return;
    }
    self.size = size;
    self.term.lock().resize(size);
    let _ = self.notifier.0.send(Msg::Resize(window_size(size)));
  }

  /// A copy of what is on the screen now.
  pub fn screen(&self) -> Screen {
    Screen::capture(&*self.term.lock())
  }
}

/// Ending a session.
impl Drop for Session {
  /// Closes the pseudo terminal, which also ends the shell or the SSH connection.
  fn drop(&mut self) {
    let _ = self.notifier.0.send(Msg::Shutdown);
  }
}

/// The size in the form the pseudo terminal takes.
fn window_size(size: Size) -> WindowSize {
  WindowSize { num_lines: size.lines, num_cols: size.columns, cell_width: 1, cell_height: 1 }
}

/// What to run for a destination. A failed SSH connection ends the session; it never starts a local shell instead.
fn options(destination: &Destination) -> Options {
  let env = HashMap::from([("TERM".to_owned(), "xterm-256color".to_owned()), ("COLORTERM".to_owned(), "truecolor".to_owned())]);
  let shell = match destination {
    // The account's own shell, started as a login shell, run directly so that its exit status is the session's.
    Destination::ThisMac => Some(Shell::new(login_shell(), vec!["-l".to_owned()])),
    // The account and address are separate arguments after `--`, so neither can be read as an option.
    Destination::Remote { user, host } => Some(Shell::new(SSH.to_owned(), vec!["-l".to_owned(), user.clone(), "--".to_owned(), host.clone()])),
  };
  Options { shell, working_directory: std::env::var_os("HOME").map(Into::into), drain_on_exit: true, env }
}

/// The shell the person configured, or the macOS default when none is set.
fn login_shell() -> String {
  std::env::var("SHELL").ok().filter(|shell| !shell.is_empty()).unwrap_or_else(|| "/bin/zsh".to_owned())
}
