//! A host and a viewer talking over the loopback interface, with a made up screen.

use futures::{executor::block_on, StreamExt as _};
use std::{
  any::Any,
  net::{SocketAddr, TcpListener, TcpStream},
  sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
  },
  thread,
};
use ws_link::{establish_host, establish_viewer, Host, HostEvent, Message, ScreenSource, VideoSink, Viewer, ViewerEvent};

/// A screen with one picture, which counts how often it was captured.
#[derive(Default)]
struct Screen {
  starts: AtomicUsize,
  picture: Vec<u8>,
}

/// Produce the one picture.
impl ScreenSource for Screen {
  /// Send the picture and count the start.
  fn start(&self, sink: VideoSink) -> Result<Box<dyn Any>, String> {
    self.starts.fetch_add(1, Ordering::SeqCst);
    let picture = self.picture.clone();
    thread::spawn(move || sink.send(picture));
    Ok(Box::new(()))
  }
}

/// Start a host for a screen and connect a viewer to it.
fn connect(
  screen: Arc<Screen>,
) -> (Host, futures::channel::mpsc::UnboundedReceiver<HostEvent>, Viewer, futures::channel::mpsc::Receiver<ViewerEvent>) {
  let (host, host_events) = Host::start("Host computer", screen).unwrap();
  let address = SocketAddr::from(([127, 0, 0, 1], host.port()));
  let (viewer, viewer_events) = Viewer::connect("Viewer computer", vec![address]).unwrap();
  (host, host_events, viewer, viewer_events)
}

/// Both ends of one connection agree on the code and can exchange a message larger than one record.
#[test]
fn both_sides_share_the_code_and_large_messages() {
  let listener = TcpListener::bind("127.0.0.1:0").unwrap();
  let address = listener.local_addr().unwrap();
  let host = thread::spawn(move || {
    let mut secure = establish_host(listener.accept().unwrap().0, "Host").unwrap();
    secure.sender.send(&Message::Video(vec![7; 300_000])).unwrap();
    (secure.peer_name, secure.code)
  });
  let mut viewer = establish_viewer(TcpStream::connect(address).unwrap(), "Viewer").unwrap();
  assert_eq!(viewer.receiver.receive().unwrap(), Message::Video(vec![7; 300_000]));
  let (peer, code) = host.join().unwrap();
  assert_eq!((peer.as_str(), viewer.peer_name.as_str()), ("Viewer", "Host"));
  assert_eq!(code, viewer.code);
}

/// Nothing is captured before the person allows, and pictures arrive afterwards.
#[test]
fn the_screen_is_captured_only_after_allowing() {
  let screen = Arc::new(Screen { picture: vec![1, 2, 3], ..Screen::default() });
  let (host, mut host_events, viewer, mut viewer_events) = connect(screen.clone());
  let Some(HostEvent::Request { id, name, code }) = block_on(host_events.next()) else { panic!("no request") };
  assert_eq!(name, "Viewer computer");
  assert_eq!(block_on(viewer_events.next()), Some(ViewerEvent::Code { name: "Host computer".into(), code }));
  assert_eq!(screen.starts.load(Ordering::SeqCst), 0);

  host.answer(id, true);
  assert_eq!(block_on(viewer_events.next()), Some(ViewerEvent::Accepted));
  assert_eq!(block_on(viewer_events.next()), Some(ViewerEvent::Video(vec![1, 2, 3])));
  assert_eq!(block_on(host_events.next()), Some(HostEvent::Watching { id, name }));

  // Leaving is noticed by the host.
  drop(viewer);
  assert_eq!(block_on(host_events.next()), Some(HostEvent::Left { id }));
}

/// A refused viewer gets no picture and the screen is never captured.
#[test]
fn a_refused_viewer_gets_nothing() {
  let screen = Arc::new(Screen::default());
  let (host, mut host_events, _viewer, mut viewer_events) = connect(screen.clone());
  let Some(HostEvent::Request { id, .. }) = block_on(host_events.next()) else { panic!("no request") };
  host.answer(id, false);
  assert!(matches!(block_on(viewer_events.next()), Some(ViewerEvent::Code { .. })));
  assert_eq!(block_on(viewer_events.next()), Some(ViewerEvent::Rejected));
  assert_eq!(screen.starts.load(Ordering::SeqCst), 0);
}

/// Unknown tags and short values are refused.
#[test]
fn malformed_messages_are_refused() {
  assert!(Message::decode(&[]).is_err());
  assert!(Message::decode(&[99]).is_err());
  assert!(Message::decode(&[1, 2, 3]).is_err());
  assert!(Message::decode(&[4, 0]).is_err());
}

/// Keep the screen connection open without producing pictures.
struct IdleScreen;

/// Retain the sink until the connection closes.
impl ScreenSource for IdleScreen {
  fn start(&self, sink: VideoSink) -> Result<Box<dyn Any>, String> {
    Ok(Box::new(sink))
  }
}

/// Chat reaches the sharing Mac only after the viewer is approved.
#[test]
fn approved_viewer_can_send_chat_to_the_host() {
  let (mut host, mut events) = Host::start("Host", Arc::new(IdleScreen)).unwrap();
  let mut chat = host.take_chat().unwrap();
  let address = SocketAddr::from(([127, 0, 0, 1], host.port()));
  let (viewer, mut viewer_events) = Viewer::connect("Viewer", vec![address]).unwrap();
  let Some(HostEvent::Request { id, .. }) = block_on(events.next()) else { panic!("no request") };
  assert!(viewer.send_chat("Too early".into()).is_err());
  host.answer(id, true);
  assert!(matches!(block_on(viewer_events.next()), Some(ViewerEvent::Code { .. })));
  assert_eq!(block_on(viewer_events.next()), Some(ViewerEvent::Accepted));
  assert!(viewer.send_chat("a".repeat(ws_link::MAX_CHAT + 1)).is_err());
  viewer.send_chat("Merhaba 👋".into()).unwrap();
  let message = block_on(chat.next()).unwrap();
  assert_eq!((message.id, message.name.as_str(), message.text.as_str()), (id, "Viewer", "Merhaba 👋"));
}
