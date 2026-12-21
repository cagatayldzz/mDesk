//! The side that shows its screen. Every viewer has to be allowed by the person before anything is captured.

use crate::{
  protocol::Message,
  secure::{establish_host, Sender},
};
use futures::{channel::mpsc, executor::block_on, SinkExt as _};
use std::{
  any::Any,
  collections::HashMap,
  io,
  net::{Shutdown, TcpListener, TcpStream},
  sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc as std_mpsc, Arc, Mutex, MutexGuard,
  },
  thread,
  time::{Duration, Instant},
};

/// Connections handled at once, waiting or watching; more are closed straight away.
const SESSION_LIMIT: usize = 4;

/// How long a request waits for an answer.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);

/// How often an idle connection is told that it is alive.
const PING_INTERVAL: Duration = Duration::from_secs(2);

/// How often waiting loops look for a closed connection.
const TICK: Duration = Duration::from_millis(100);

/// Where a screen source puts encoded pictures. It holds one picture: a source that is faster than the network waits, and skips
/// screen updates before encoding them, never after.
#[derive(Clone)]
pub struct VideoSink(std_mpsc::SyncSender<Vec<u8>>);

/// The source's side of the sink.
impl VideoSink {
  /// Hands over the next picture, waiting while the previous one is still being sent. False once the viewer is gone.
  pub fn send(&self, picture: Vec<u8>) -> bool {
    self.0.send(picture).is_ok()
  }
}

/// Where the pictures come from. The link knows nothing about screens, which also lets tests use a made up source.
pub trait ScreenSource: Send + Sync {
  /// Starts producing pictures into the sink. Production stops when the returned value is dropped.
  fn start(&self, sink: VideoSink) -> Result<Box<dyn Any>, String>;
}

/// What the interface has to show or ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostEvent {
  /// Someone asks to see the screen; answer with [`Host::answer`].
  Request { id: u64, name: String, code: String },
  /// An allowed viewer is now receiving the screen.
  Watching { id: u64, name: String },
  /// A request or a viewer is gone.
  Left { id: u64 },
  /// The screen could not be captured.
  Failed(String),
}

/// A message from an approved viewer, tied to that viewer's session.
#[derive(Debug)]
pub struct ChatEvent {
  pub id: u64,
  pub name: String,
  pub text: String,
}

/// What the host keeps about a connection.
struct Session {
  /// Closing this ends the connection from outside its thread.
  stream: TcpStream,
  /// Takes the person's answer.
  answer: std_mpsc::Sender<bool>,
}

/// State shared by the host and its threads.
struct Shared {
  name: String,
  source: Arc<dyn ScreenSource>,
  sessions: Mutex<HashMap<u64, Session>>,
  events: mpsc::UnboundedSender<HostEvent>,
  chat: mpsc::Sender<ChatEvent>,
  stopped: AtomicBool,
  next: AtomicU64,
}

/// Access to the shared state.
impl Shared {
  /// The sessions, also after a panic elsewhere: the map stays valid between operations.
  fn sessions(&self) -> MutexGuard<'_, HashMap<u64, Session>> {
    self.sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
  }
}

/// A listening host. Dropping it closes every connection.
pub struct Host {
  port: u16,
  shared: Arc<Shared>,
  incoming_chat: Option<mpsc::Receiver<ChatEvent>>,
}

/// Control of the host.
impl Host {
  /// Starts listening on a free port.
  pub fn start(name: &str, source: Arc<dyn ScreenSource>) -> io::Result<(Self, mpsc::UnboundedReceiver<HostEvent>)> {
    let listener = TcpListener::bind(("0.0.0.0", 0))?;
    // Accepting without blocking lets the thread notice that the host was dropped.
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let (events, receiver) = mpsc::unbounded();
    let (chat, incoming_chat) = mpsc::channel(16);
    let shared = Arc::new(Shared {
      name: name.to_string(),
      source,
      sessions: Mutex::default(),
      events,
      chat,
      stopped: AtomicBool::new(false),
      next: AtomicU64::new(1),
    });
    let accepting = shared.clone();
    thread::Builder::new().name("host-accept".into()).spawn(move || accept(listener, accepting))?;
    Ok((Self { port, shared, incoming_chat: Some(incoming_chat) }, receiver))
  }

  /// Take the bounded stream of chat messages for this host.
  pub fn take_chat(&mut self) -> Option<mpsc::Receiver<ChatEvent>> {
    self.incoming_chat.take()
  }

  /// The port viewers connect to.
  pub fn port(&self) -> u16 {
    self.port
  }

  /// Passes on the person's answer to a request.
  pub fn answer(&self, id: u64, allow: bool) {
    if let Some(session) = self.shared.sessions().get(&id) {
      // The session may have ended in the meantime, which needs no handling.
      let _ = session.answer.send(allow);
    }
  }

  /// Ends one connection.
  pub fn disconnect(&self, id: u64) {
    if let Some(session) = self.shared.sessions().get(&id) {
      let _ = session.stream.shutdown(Shutdown::Both);
    }
  }
}

/// Stopping the host.
impl Drop for Host {
  /// Close every connection so that no screen keeps being sent.
  fn drop(&mut self) {
    self.shared.stopped.store(true, Ordering::SeqCst);
    for session in self.shared.sessions().values() {
      let _ = session.stream.shutdown(Shutdown::Both);
    }
  }
}

/// Accept connections until the host is dropped, each on its own thread.
fn accept(listener: TcpListener, shared: Arc<Shared>) {
  while !shared.stopped.load(Ordering::SeqCst) {
    let Ok((stream, _)) = listener.accept() else {
      thread::sleep(TICK);
      continue;
    };
    let id = shared.next.fetch_add(1, Ordering::SeqCst);
    let (answer, answered) = std_mpsc::channel();
    let registered = {
      let mut sessions = shared.sessions();
      // The accepted socket inherits non-blocking mode on macOS, which the session does not want.
      match (sessions.len() < SESSION_LIMIT && stream.set_nonblocking(false).is_ok(), stream.try_clone()) {
        (true, Ok(copy)) => {
          sessions.insert(id, Session { stream: copy, answer });
          true
        }
        _ => false,
      }
    };
    if registered {
      let session = shared.clone();
      let spawned = thread::Builder::new().name("host-session".into()).spawn(move || {
        // A failed handshake or a dropped connection ends only this session.
        let _ = serve(id, stream, &answered, &session);
        session.sessions().remove(&id);
        let _ = session.events.unbounded_send(HostEvent::Left { id });
      });
      if spawned.is_err() {
        shared.sessions().remove(&id);
      }
    }
  }
}

/// One connection, from handshake to the last picture.
fn serve(id: u64, stream: TcpStream, answered: &std_mpsc::Receiver<bool>, shared: &Shared) -> io::Result<()> {
  let control = stream.try_clone()?;
  let secure = establish_host(stream, &shared.name)?;
  let (mut sender, mut receiver) = (secure.sender, secure.receiver);
  // The reader also detects departures while the host is waiting for approval.
  control.set_read_timeout(None)?;
  let gone = Arc::new(AtomicBool::new(false));
  let closed = gone.clone();
  let reader = control.try_clone()?;
  let approved = Arc::new(AtomicBool::new(false));
  let can_chat = approved.clone();
  let mut chat = shared.chat.clone();
  let name = secure.peer_name.clone();
  thread::Builder::new().name("host-watch".into()).spawn(move || {
    while let Ok(Message::Chat(text)) = receiver.receive() {
      // Never forward messages from an unapproved socket. A slow interface applies backpressure.
      if !can_chat.load(Ordering::Acquire) || text.trim().is_empty() {
        break;
      }
      if block_on(chat.send(ChatEvent { id, name: name.clone(), text })).is_err() {
        break;
      }
    }
    closed.store(true, Ordering::SeqCst);
    let _ = reader.shutdown(Shutdown::Both);
  })?;
  let over = || gone.load(Ordering::SeqCst) || shared.stopped.load(Ordering::SeqCst);
  let _ = shared.events.unbounded_send(HostEvent::Request { id, name: secure.peer_name.clone(), code: secure.code });

  let result = stream_screen(id, &secure.peer_name, &mut sender, answered, shared, &over, &approved);
  // Closing also ends the watching thread.
  let _ = control.shutdown(Shutdown::Both);
  result
}

/// Wait for the person's answer, then send pictures for as long as the viewer stays.
fn stream_screen(
  id: u64,
  peer: &str,
  sender: &mut Sender,
  answered: &std_mpsc::Receiver<bool>,
  shared: &Shared,
  over: &dyn Fn() -> bool,
  approved: &AtomicBool,
) -> io::Result<()> {
  let asked = Instant::now();
  let mut pinged = Instant::now();
  let allowed = loop {
    if over() {
      return Ok(());
    }
    match answered.recv_timeout(TICK) {
      Ok(allowed) => break allowed,
      Err(std_mpsc::RecvTimeoutError::Disconnected) => break false,
      Err(std_mpsc::RecvTimeoutError::Timeout) if asked.elapsed() >= ANSWER_TIMEOUT => break false,
      Err(std_mpsc::RecvTimeoutError::Timeout) => {}
    }
    if pinged.elapsed() >= PING_INTERVAL {
      sender.send(&Message::Ping)?;
      pinged = Instant::now();
    }
  };
  if !allowed {
    return sender.send(&Message::Rejected);
  }
  // Authorize incoming chat before notifying the viewer it can send.
  approved.store(true, Ordering::Release);
  sender.send(&Message::Accepted)?;
  let (sink, pictures) = std_mpsc::sync_channel(1);
  // Capture starts only here, after the person allowed this viewer.
  let capture = match shared.source.start(VideoSink(sink)) {
    Ok(capture) => capture,
    Err(reason) => {
      let _ = shared.events.unbounded_send(HostEvent::Failed(reason.clone()));
      return sender.send(&Message::Unavailable(reason));
    }
  };
  let _ = shared.events.unbounded_send(HostEvent::Watching { id, name: peer.to_string() });
  while !over() {
    match pictures.recv_timeout(PING_INTERVAL) {
      Ok(picture) => sender.send(&Message::Video(picture))?,
      // A still screen produces no pictures.
      Err(std_mpsc::RecvTimeoutError::Timeout) => sender.send(&Message::Ping)?,
      Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
    }
  }
  // The receiving end goes first, so that a source blocked in `send` can finish.
  drop(pictures);
  drop(capture);
  Ok(())
}
