//! The side that looks at another computer's screen.

use crate::{
  protocol::{Message, MAX_CHAT},
  secure::{establish_viewer, Sender},
};
use futures::{channel::mpsc, executor::block_on, SinkExt as _};
use std::{
  io,
  net::{Shutdown, SocketAddr, TcpStream},
  sync::{Arc, Mutex, MutexGuard},
  thread,
  time::Duration,
};

/// How long to wait for an address to answer.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// The host pings every two seconds, so this much silence means it is gone.
const SILENCE_TIMEOUT: Duration = Duration::from_secs(10);

/// What happens on the connection, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewerEvent {
  /// Connected; the person at the host has to compare this code and allow.
  Code { name: String, code: String },
  /// Allowed; pictures follow.
  Accepted,
  /// One encoded picture.
  Video(Vec<u8>),
  /// The host refused.
  Rejected,
  /// The connection ended, with the reason when it was a failure.
  Closed(Option<String>),
}

/// The socket of the connection, if it is still wanted.
#[derive(Default)]
struct Link {
  stream: Option<TcpStream>,
  cancelled: bool,
  /// Queues messages only while the peer has approved the viewer.
  chat: Option<std::sync::mpsc::SyncSender<String>>,
}

/// Lock the link, also after a panic elsewhere.
fn lock(link: &Mutex<Link>) -> MutexGuard<'_, Link> {
  link.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A connection to a host. Dropping it disconnects.
pub struct Viewer {
  link: Arc<Mutex<Link>>,
}

/// Creating the connection.
impl Viewer {
  /// Connects in the background to the first address that answers. The channel holds one event, so pictures are read from
  /// the network only as fast as they are shown.
  pub fn connect(name: &str, addresses: Vec<SocketAddr>) -> io::Result<(Self, mpsc::Receiver<ViewerEvent>)> {
    let (mut events, receiver) = mpsc::channel(1);
    let link = Arc::new(Mutex::new(Link::default()));
    let (name, shared) = (name.to_string(), link.clone());
    thread::Builder::new().name("viewer".into()).spawn(move || {
      let result = run(&name, &addresses, &shared, &mut events);
      lock(&shared).chat = None;
      let end = match result {
        Ok(()) => return,
        Err(error) => error,
      };
      // A connection closed by this side needs no message.
      if !lock(&shared).cancelled {
        let reason = if end.kind() == io::ErrorKind::UnexpectedEof { None } else { Some(end.to_string()) };
        let _ = block_on(events.send(ViewerEvent::Closed(reason)));
      }
    })?;
    Ok((Self { link }, receiver))
  }

  /// Queue a chat message without blocking the interface.
  pub fn send_chat(&self, text: String) -> io::Result<()> {
    if text.trim().is_empty() || text.len() > MAX_CHAT {
      return Err(io::Error::new(io::ErrorKind::InvalidInput, "Enter a message within the size limit."));
    }
    let link = lock(&self.link);
    let chat = link.chat.as_ref().ok_or(io::ErrorKind::NotConnected)?;
    chat.try_send(text).map_err(|error| match error {
      std::sync::mpsc::TrySendError::Full(_) => io::Error::new(io::ErrorKind::WouldBlock, "Chat is busy. Try again."),
      std::sync::mpsc::TrySendError::Disconnected(_) => io::ErrorKind::NotConnected.into(),
    })
  }
}

/// Disconnecting.
impl Drop for Viewer {
  /// Close the socket so that the thread ends and the host stops capturing.
  fn drop(&mut self) {
    let mut link = lock(&self.link);
    link.cancelled = true;
    link.chat = None;
    if let Some(stream) = &link.stream {
      let _ = stream.shutdown(Shutdown::Both);
    }
  }
}

/// Connect, secure the connection and forward what the host sends.
fn run(name: &str, addresses: &[SocketAddr], link: &Mutex<Link>, events: &mut mpsc::Sender<ViewerEvent>) -> io::Result<()> {
  let mut failure = io::Error::new(io::ErrorKind::NotFound, "The other computer has no address");
  let mut connected = None;
  for address in addresses {
    match TcpStream::connect_timeout(address, CONNECT_TIMEOUT) {
      Ok(stream) => {
        connected = Some(stream);
        break;
      }
      Err(error) => failure = error,
    }
  }
  let Some(stream) = connected else {
    return Err(failure);
  };
  {
    let mut link = lock(link);
    // The person may have given up while the connection was being made.
    if link.cancelled {
      return Ok(());
    }
    link.stream = Some(stream.try_clone()?);
  }
  let timing = stream.try_clone()?;
  let secure = establish_viewer(stream, name)?;
  timing.set_read_timeout(Some(SILENCE_TIMEOUT))?;
  let mut receiver = secure.receiver;
  // The writer stays idle until approval and uses the same encrypted connection.
  let mut sender = Some(secure.sender);
  // A full channel blocks here; a dropped receiver ends the loop.
  let mut emit = |event| block_on(events.send(event)).map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe));
  emit(ViewerEvent::Code { name: secure.peer_name, code: secure.code })?;
  loop {
    match receiver.receive()? {
      Message::Accepted => {
        let writer = sender.take().ok_or(io::ErrorKind::InvalidData)?;
        let mut state = lock(link);
        if state.cancelled {
          return Ok(());
        }
        state.chat = Some(chat_writer(writer, timing.try_clone()?)?);
        drop(state);
        emit(ViewerEvent::Accepted)?;
      }
      Message::Video(picture) => emit(ViewerEvent::Video(picture))?,
      Message::Rejected => return emit(ViewerEvent::Rejected),
      Message::Unavailable(reason) => return emit(ViewerEvent::Closed(Some(reason))),
      Message::Ping => {}
      Message::Commit(_) | Message::Challenge(_) | Message::Reveal(_) | Message::Chat(_) => return Err(io::ErrorKind::InvalidData.into()),
    }
  }
}

/// Own the socket writer on a background thread and bound queued outgoing messages.
fn chat_writer(mut writer: Sender, stream: TcpStream) -> io::Result<std::sync::mpsc::SyncSender<String>> {
  let (outgoing, queued) = std::sync::mpsc::sync_channel(8);
  thread::Builder::new().name("viewer-chat".into()).spawn(move || {
    while let Ok(text) = queued.recv() {
      // A partial write ends the connection, so another message cannot follow it.
      if writer.send(&Message::Chat(text)).is_err() {
        let _ = stream.shutdown(Shutdown::Both);
        break;
      }
    }
  })?;
  Ok(outgoing)
}
