//! Finding the other computers on the local network with Bonjour (multicast DNS).

use futures::channel::mpsc;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::{
  io,
  net::{IpAddr, SocketAddr},
  thread,
};

/// Another computer that shares its screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
  /// The full service name, which is what is reported again when the computer leaves.
  pub key: String,
  /// A random value of the sharing session, to recognize one's own announcement.
  pub id: String,
  /// The computer's name.
  pub name: String,
  /// Where it listens.
  pub addresses: Vec<SocketAddr>,
}

/// A change of the computers in sight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeerEvent {
  /// A computer appeared or changed.
  Found(Peer),
  /// The computer with this key is gone.
  Lost(String),
}

/// The Bonjour service type of the product.
fn service_type() -> String {
  format!("_{}._tcp.local.", ws_product::slug())
}

/// Turn a library failure into an I/O error.
fn failed(error: mdns_sd::Error) -> io::Error {
  io::Error::other(format!("Network discovery failed: {error}"))
}

/// The multicast DNS responder of this process.
pub struct Network {
  daemon: ServiceDaemon,
}

/// Looking for computers and announcing this one.
impl Network {
  /// Starts the responder.
  pub fn new() -> io::Result<Self> {
    Ok(Self { daemon: ServiceDaemon::new().map_err(failed)? })
  }

  /// Reports the computers that share their screen, for as long as the network lives.
  pub fn browse(&self) -> io::Result<mpsc::UnboundedReceiver<PeerEvent>> {
    let found = self.daemon.browse(&service_type()).map_err(failed)?;
    let (events, receiver) = mpsc::unbounded();
    thread::Builder::new().name("discovery".into()).spawn(move || {
      while let Ok(event) = found.recv() {
        let event = match event {
          ServiceEvent::ServiceResolved(service) => {
            // Only IPv4 for now: a link-local IPv6 address also needs the interface it belongs to.
            let addresses: Vec<SocketAddr> =
              service.get_addresses_v4().into_iter().map(|address| SocketAddr::new(IpAddr::V4(address), service.get_port())).collect();
            let (Some(id), Some(name)) = (service.get_property_val_str("id"), service.get_property_val_str("name")) else {
              continue;
            };
            if addresses.is_empty() {
              continue;
            }
            PeerEvent::Found(Peer { key: service.get_fullname().to_string(), id: id.to_string(), name: name.to_string(), addresses })
          }
          ServiceEvent::ServiceRemoved(_, key) => PeerEvent::Lost(key),
          _ => continue,
        };
        if events.unbounded_send(event).is_err() {
          break;
        }
      }
    })?;
    Ok(receiver)
  }

  /// Announces that this computer shares its screen on `port`, until the returned value is dropped.
  pub fn advertise(&self, name: &str, port: u16) -> io::Result<Advertisement> {
    let mut random = [0; 6];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(format!("No random numbers: {error}")))?;
    let id: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    // A label of a service name holds at most 63 bytes, and a dot would split it.
    let mut label = String::new();
    for character in name.chars().filter(|character| *character != '.') {
      if label.len() + character.len_utf8() > 40 {
        break;
      }
      label.push(character);
    }
    let properties = [("id", id.as_str()), ("name", name)];
    let service = ServiceInfo::new(&service_type(), &format!("{label} {id}"), &format!("{id}.local."), "", port, &properties[..])
      .map_err(failed)?
      .enable_addr_auto();
    let key = service.get_fullname().to_string();
    self.daemon.register(service).map_err(failed)?;
    Ok(Advertisement { daemon: self.daemon.clone(), key, id })
  }
}

/// Stopping the responder.
impl Drop for Network {
  /// End the responder's thread.
  fn drop(&mut self) {
    let _ = self.daemon.shutdown();
  }
}

/// A live announcement.
pub struct Advertisement {
  daemon: ServiceDaemon,
  key: String,
  id: String,
}

/// Facts about the announcement.
impl Advertisement {
  /// The random value announced with the service.
  pub fn id(&self) -> &str {
    &self.id
  }
}

/// Withdrawing the announcement.
impl Drop for Advertisement {
  /// Tell the network that this computer no longer shares.
  fn drop(&mut self) {
    let _ = self.daemon.unregister(&self.key);
  }
}
