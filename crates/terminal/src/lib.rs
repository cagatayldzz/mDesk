//! Terminal sessions: this Mac's own shell, or the system SSH client, running in a pseudo terminal.

mod destination;
mod explain;
mod keys;
mod screen;
mod session;

pub use destination::{Destination, InvalidDestination};
pub use explain::explain_exit;
pub use keys::encode_key;
pub use screen::{Run, Screen, Shade};
pub use session::{Session, SessionEvent, Size};
