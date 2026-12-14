//! The encrypted channel: a Noise XX handshake over TCP, followed by an exchange that gives both sides the same six digits.
//! The people at the two computers compare the digits, which is what rules out someone sitting between them.

use crate::protocol::{Message, MAX_MESSAGE};
use sha2::{Digest, Sha256};
use snow::{Builder, StatelessTransportState};
use std::{
  io::{self, Read, Write},
  net::TcpStream,
  sync::Arc,
  time::Duration,
};

/// The Noise protocol both sides speak.
const PATTERN: &str = "Noise_XX_25519_ChaChaPoly_SHA256";

/// The largest Noise message, fixed by the protocol.
const RECORD: usize = 65535;

/// The bytes of a record left for content after the authentication tag.
const CHUNK: usize = RECORD - 16;

/// The longest computer name that is kept, in bytes.
const NAME_LIMIT: usize = 200;

/// How long the other side may take for a step of the handshake.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// An established connection.
pub struct Secure {
  /// The name the other computer gave itself. It is not proof of who it is; the code is.
  pub peer_name: String,
  /// Six digits that are the same on both computers when nobody is in between.
  pub code: String,
  /// The writing half.
  pub sender: Sender,
  /// The reading half.
  pub receiver: Receiver,
}

/// Writes encrypted messages.
pub struct Sender {
  stream: TcpStream,
  state: Arc<StatelessTransportState>,
  nonce: u64,
}

/// Reads encrypted messages.
pub struct Receiver {
  stream: TcpStream,
  state: Arc<StatelessTransportState>,
  nonce: u64,
}

/// Turn a library failure into an I/O error, which is what every caller handles.
fn noise(error: snow::Error) -> io::Error {
  io::Error::new(io::ErrorKind::InvalidData, format!("Encryption failed: {error}"))
}

/// Write one length-prefixed record.
fn write_record(stream: &mut TcpStream, record: &[u8]) -> io::Result<()> {
  let length = u16::try_from(record.len()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Record too large"))?;
  let mut framed = Vec::with_capacity(record.len() + 2);
  framed.extend_from_slice(&length.to_be_bytes());
  framed.extend_from_slice(record);
  stream.write_all(&framed)
}

/// Read one length-prefixed record.
fn read_record(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
  let mut length = [0; 2];
  stream.read_exact(&mut length)?;
  let mut record = vec![0; usize::from(u16::from_be_bytes(length))];
  stream.read_exact(&mut record)?;
  Ok(record)
}

/// Sending of messages.
impl Sender {
  /// Encrypts and sends one message, split over as many records as it needs.
  pub fn send(&mut self, message: &Message) -> io::Result<()> {
    let body = message.encode();
    if body.len() > MAX_MESSAGE {
      return Err(io::Error::new(io::ErrorKind::InvalidInput, "Message too large"));
    }
    // The total length leads the first record, so the reader knows when the message is complete.
    let mut plain = Vec::with_capacity(body.len() + 4);
    plain.extend_from_slice(&(body.len() as u32).to_be_bytes());
    plain.extend_from_slice(&body);
    let mut record = vec![0; RECORD];
    for chunk in plain.chunks(CHUNK) {
      let length = self.state.write_message(self.nonce, chunk, &mut record).map_err(noise)?;
      self.nonce += 1;
      write_record(&mut self.stream, &record[..length])?;
    }
    Ok(())
  }
}

/// Receiving of messages.
impl Receiver {
  /// Waits for the next message.
  pub fn receive(&mut self) -> io::Result<Message> {
    let mut plain = self.chunk()?;
    let header: [u8; 4] = plain.get(..4).and_then(|header| header.try_into().ok()).ok_or(io::ErrorKind::InvalidData)?;
    let total = u32::from_be_bytes(header) as usize;
    if total > MAX_MESSAGE {
      return Err(io::Error::new(io::ErrorKind::InvalidData, "The other computer sent a message that is too large"));
    }
    while plain.len() < total + 4 {
      let next = self.chunk()?;
      // An empty record would let a peer keep this loop busy without ever finishing the message.
      if next.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
      }
      plain.extend_from_slice(&next);
    }
    if plain.len() != total + 4 {
      return Err(io::ErrorKind::InvalidData.into());
    }
    Message::decode(&plain[4..])
  }

  /// Reads and decrypts one record.
  fn chunk(&mut self) -> io::Result<Vec<u8>> {
    let record = read_record(&mut self.stream)?;
    let mut plain = vec![0; record.len()];
    let length = self.state.read_message(self.nonce, &record, &mut plain).map_err(noise)?;
    self.nonce += 1;
    plain.truncate(length);
    Ok(plain)
  }
}

/// Cut a name to the limit without splitting a character.
fn limited(name: &str) -> &str {
  let mut end = name.len().min(NAME_LIMIT);
  while !name.is_char_boundary(end) {
    end -= 1;
  }
  &name[..end]
}

/// Run the three Noise messages. The host sends its name in the second and the viewer in the third, both encrypted.
fn handshake(mut stream: TcpStream, name: &str, viewer: bool) -> io::Result<(String, Vec<u8>, Sender, Receiver)> {
  stream.set_nodelay(true)?;
  stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
  stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT))?;
  // A fresh key for every connection: nothing is stored, and the code is what identifies the session.
  let builder = Builder::new(PATTERN.parse().map_err(noise)?);
  let key = builder.generate_keypair().map_err(noise)?;
  let builder = builder.local_private_key(&key.private).map_err(noise)?;
  let mut state = if viewer { builder.build_initiator() } else { builder.build_responder() }.map_err(noise)?;
  let mut peer_name = String::new();
  let mut buffer = vec![0; RECORD];
  for step in 0..3 {
    // The viewer writes the first and third message, the host the second.
    if (step % 2 == 0) == viewer {
      let payload = if step == 0 { &[] } else { limited(name).as_bytes() };
      let length = state.write_message(payload, &mut buffer).map_err(noise)?;
      write_record(&mut stream, &buffer[..length])?;
    } else {
      let record = read_record(&mut stream)?;
      let length = state.read_message(&record, &mut buffer).map_err(noise)?;
      if step > 0 {
        peer_name = limited(&String::from_utf8_lossy(&buffer[..length])).to_string();
      }
    }
  }
  let hash = state.get_handshake_hash().to_vec();
  let state = Arc::new(state.into_stateless_transport_mode().map_err(noise)?);
  let sender = Sender { stream: stream.try_clone()?, state: state.clone(), nonce: 0 };
  Ok((peer_name, hash, sender, Receiver { stream, state, nonce: 0 }))
}

/// A random value for the code exchange.
fn random() -> io::Result<[u8; 32]> {
  let mut value = [0; 32];
  getrandom::fill(&mut value).map_err(|error| io::Error::other(format!("No random numbers: {error}")))?;
  Ok(value)
}

/// The six digits both sides show.
fn code(hash: &[u8], viewer: &[u8; 32], host: &[u8; 32]) -> String {
  let digest = Sha256::new().chain_update(hash).chain_update(viewer).chain_update(host).finalize();
  let mut bytes = [0; 8];
  bytes.copy_from_slice(&digest[..8]);
  let number = u64::from_be_bytes(bytes) % 1_000_000;
  format!("{:03} {:03}", number / 1000, number % 1000)
}

/// Secures a connection from the side that asks to see a screen.
pub fn establish_viewer(stream: TcpStream, name: &str) -> io::Result<Secure> {
  let (peer_name, hash, mut sender, mut receiver) = handshake(stream, name, true)?;
  // The viewer commits to its value first: without that, someone in between could choose values until two codes match.
  let mine = random()?;
  sender.send(&Message::Commit(Sha256::digest(mine).into()))?;
  let Message::Challenge(theirs) = receiver.receive()? else {
    return Err(io::ErrorKind::InvalidData.into());
  };
  sender.send(&Message::Reveal(mine))?;
  Ok(Secure { peer_name, code: code(&hash, &mine, &theirs), sender, receiver })
}

/// Secures a connection from the side whose screen is asked for.
pub fn establish_host(stream: TcpStream, name: &str) -> io::Result<Secure> {
  let (peer_name, hash, mut sender, mut receiver) = handshake(stream, name, false)?;
  let Message::Commit(commitment) = receiver.receive()? else {
    return Err(io::ErrorKind::InvalidData.into());
  };
  let mine = random()?;
  sender.send(&Message::Challenge(mine))?;
  let Message::Reveal(theirs) = receiver.receive()? else {
    return Err(io::ErrorKind::InvalidData.into());
  };
  if <[u8; 32]>::from(Sha256::digest(theirs)) != commitment {
    return Err(io::Error::new(io::ErrorKind::InvalidData, "The other computer changed its value"));
  }
  Ok(Secure { peer_name, code: code(&hash, &theirs, &mine), sender, receiver })
}
