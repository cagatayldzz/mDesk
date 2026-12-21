//! The messages that travel inside the encrypted connection: one tag byte, then the payload.

use std::io;

/// The largest message either side accepts, so that a broken or hostile peer cannot make the app allocate without bound.
pub const MAX_MESSAGE: usize = 8 * 1024 * 1024;

/// Maximum UTF-8 bytes in one chat message.
pub const MAX_CHAT: usize = 2048;

/// Everything the two sides say to each other after the handshake.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
  /// Viewer to host: a hash that fixes the viewer's random value before it sees the host's.
  Commit([u8; 32]),
  /// Host to viewer: the host's random value.
  Challenge([u8; 32]),
  /// Viewer to host: the random value behind the commitment.
  Reveal([u8; 32]),
  /// Host to viewer: the person allowed the viewer.
  Accepted,
  /// Host to viewer: the person refused, or did not answer in time.
  Rejected,
  /// Host to viewer: the screen cannot be captured, with the reason.
  Unavailable(String),
  /// Host to viewer: one encoded picture.
  Video(Vec<u8>),
  /// Host to viewer: nothing to show right now, but the connection is alive.
  Ping,
  /// Viewer to host after approval: a plain-text chat message.
  Chat(String),
}

/// Conversion between messages and bytes.
impl Message {
  /// The bytes to send for this message.
  pub fn encode(&self) -> Vec<u8> {
    let (tag, payload): (u8, &[u8]) = match self {
      Self::Commit(value) => (1, value),
      Self::Challenge(value) => (2, value),
      Self::Reveal(value) => (3, value),
      Self::Accepted => (4, &[]),
      Self::Rejected => (5, &[]),
      Self::Unavailable(reason) => (6, reason.as_bytes()),
      Self::Video(data) => (7, data),
      Self::Ping => (8, &[]),
      Self::Chat(text) => (9, text.as_bytes()),
    };
    let mut bytes = Vec::with_capacity(payload.len() + 1);
    bytes.push(tag);
    bytes.extend_from_slice(payload);
    bytes
  }

  /// Reads a message, refusing unknown tags and payloads of the wrong size.
  pub fn decode(bytes: &[u8]) -> io::Result<Self> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Unknown message from the other computer");
    let (&tag, payload) = bytes.split_first().ok_or_else(invalid)?;
    let value = || <[u8; 32]>::try_from(payload).map_err(|_| invalid());
    let empty = |message: Self| if payload.is_empty() { Ok(message) } else { Err(invalid()) };
    match tag {
      1 => value().map(Self::Commit),
      2 => value().map(Self::Challenge),
      3 => value().map(Self::Reveal),
      4 => empty(Self::Accepted),
      5 => empty(Self::Rejected),
      6 => Ok(Self::Unavailable(String::from_utf8_lossy(payload).into_owned())),
      7 => Ok(Self::Video(payload.to_vec())),
      8 => empty(Self::Ping),
      9 if !payload.is_empty() && payload.len() <= MAX_CHAT => String::from_utf8(payload.to_vec()).map(Self::Chat).map_err(|_| invalid()),
      _ => Err(invalid()),
    }
  }
}
