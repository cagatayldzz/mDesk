//! Sessions, destinations, key encoding and failure messages.

use futures::{executor::block_on, StreamExt as _};
use std::time::{Duration, Instant};
use ws_terminal::{encode_key, explain_exit, Destination, Session, SessionEvent, Size};

/// The size used by the sessions below.
const SIZE: Size = Size { columns: 80, lines: 24 };

/// Waits until the screen shows `needle`, or fails after a while.
fn wait_for(session: &Session, needle: &str) {
  let deadline = Instant::now() + Duration::from_secs(10);
  while Instant::now() < deadline {
    if session.screen().text().contains(needle) {
      return;
    }
    std::thread::sleep(Duration::from_millis(50));
  }
  panic!("The screen never showed {needle:?}:\n{}", session.screen().text());
}

/// The local shell takes input, shows output and follows a resize, with no network involved.
#[test]
fn the_local_shell_runs_commands() {
  let (mut session, _events) = Session::start(Destination::ThisMac, SIZE).unwrap();
  assert_eq!(session.destination().label(), "This Mac");
  session.write(b"echo $((6*7))marker\r".to_vec());
  wait_for(&session, "42marker");
  session.resize(Size { columns: 100, lines: 30 });
  assert_eq!(session.screen().lines.len(), 30);
}

/// An interrupt stops a running command and the shell is usable again.
#[test]
fn interrupt_stops_a_running_command() {
  let (session, _events) = Session::start(Destination::ThisMac, SIZE).unwrap();
  session.write(b"sleep 30\r".to_vec());
  std::thread::sleep(Duration::from_millis(500));
  session.interrupt();
  session.write(b"echo after$((1+1))\r".to_vec());
  wait_for(&session, "after2");
}

/// Leaving the shell ends the session with its exit code.
#[test]
fn leaving_the_shell_ends_the_session() {
  let (session, mut events) = Session::start(Destination::ThisMac, SIZE).unwrap();
  session.write(b"exit 3\r".to_vec());
  let ended = block_on(async {
    while let Some(event) = events.next().await {
      if let SessionEvent::Ended(code) = event {
        return Some(code);
      }
    }
    None
  });
  assert_eq!(ended, Some(Some(3)));
}

/// Only well-formed accounts and addresses are accepted, so nothing can pose as an SSH option.
#[test]
fn remote_destinations_are_checked() {
  assert_eq!(Destination::remote(" ada ", " mac.local ").unwrap().label(), "ada@mac.local");
  assert!(Destination::remote("", "mac.local").is_err());
  assert!(Destination::remote("ada", "").is_err());
  assert!(Destination::remote("ada", "-oProxyCommand=x").is_err());
  assert!(Destination::remote("-l", "mac.local").is_err());
  assert!(Destination::remote("ada", "mac.local other").is_err());
  assert!(Destination::remote("ada@evil", "mac.local").is_err());
}

/// A failed connection ends the session instead of falling back to a local shell.
///
/// The host is a name under `.invalid`, which can never resolve (RFC 6761), so SSH fails at once on every machine. A loopback
/// address would not do: a computer with Remote Login switched on, such as a CI runner, accepts the connection and waits for a
/// password for ever.
#[test]
fn an_unreachable_remote_never_starts_a_local_shell() {
  let destination = Destination::remote("nobody", "unreachable.invalid").unwrap();
  let (session, mut events) = Session::start(destination, SIZE).unwrap();
  // Poll with a limit, so that a session that never ends fails the test instead of hanging it.
  let deadline = Instant::now() + Duration::from_secs(30);
  let mut ended = None;
  while Instant::now() < deadline && ended.is_none() {
    while let Ok(event) = events.try_recv() {
      if let SessionEvent::Ended(code) = event {
        ended = Some(code);
      }
    }
    std::thread::sleep(Duration::from_millis(50));
  }
  // Whatever the other end says, SSH itself ended; it is never a local prompt.
  assert!(ended.is_some(), "The session did not end:\n{}", session.screen().text());
  assert!(!session.screen().text().contains("echo"));
}

/// The three failures the issue names get their own message, and a local session never gets one.
#[test]
fn ssh_failures_are_explained() {
  let remote = Destination::remote("ada", "mac.local").unwrap();
  let refused = explain_exit(&remote, Some(255), "ssh: connect to host mac.local port 22: Connection refused").unwrap();
  assert!(refused.contains("Remote Login"));
  let rejected = explain_exit(&remote, Some(255), "ada@mac.local: Permission denied (publickey,password).").unwrap();
  assert!(rejected.contains("rejected"));
  let dropped = explain_exit(&remote, Some(255), "Connection to mac.local closed by remote host.").unwrap();
  assert!(dropped.contains("dropped"));
  // The remote shell's own status is not a connection problem.
  assert!(explain_exit(&remote, Some(1), "").is_none());
  assert!(explain_exit(&Destination::ThisMac, Some(255), "Connection refused").is_none());
}

/// Keys become the sequences terminal programs expect.
#[test]
fn keys_are_encoded_for_the_program() {
  assert_eq!(encode_key("c", Some("c"), true, false, false), Some(vec![3]));
  assert_eq!(encode_key("a", Some("a"), false, false, false), Some(b"a".to_vec()));
  assert_eq!(encode_key("a", Some("a"), false, true, false), Some(b"\x1ba".to_vec()));
  assert_eq!(encode_key("up", None, false, false, false), Some(b"\x1b[A".to_vec()));
  assert_eq!(encode_key("up", None, false, false, true), Some(b"\x1bOA".to_vec()));
  assert_eq!(encode_key("enter", None, false, false, false), Some(b"\r".to_vec()));
  assert_eq!(encode_key("backspace", None, false, false, false), Some(vec![0x7f]));
  assert_eq!(encode_key("shift", None, false, false, false), None);
}
