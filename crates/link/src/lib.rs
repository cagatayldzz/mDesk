//! Discovery, the encrypted connection and the wire protocol between two computers.

mod discovery;
mod host;
mod protocol;
mod secure;
mod viewer;

pub use discovery::{Advertisement, Network, Peer, PeerEvent};
pub use host::{ChatEvent, Host, HostEvent, ScreenSource, VideoSink};
pub use protocol::{Message, MAX_CHAT, MAX_MESSAGE};
pub use secure::{establish_host, establish_viewer, Receiver, Secure, Sender};
pub use viewer::{Viewer, ViewerEvent};
