//! Turning how an SSH session ended into a sentence a person can act on.

use crate::Destination;

/// What SSH reports when it fails before or after connecting, as opposed to the remote command's own status.
const SSH_FAILURE: i32 = 255;

/// A message for a session that ended, or `None` when it simply finished or was closed on purpose.
///
/// `code` is the exit status and `output` the text that was on the screen at the end.
pub fn explain_exit(destination: &Destination, code: Option<i32>, output: &str) -> Option<String> {
  let Destination::Remote { user, host } = destination else {
    return None;
  };
  // Any other status is the remote shell's own, which is not a connection problem.
  if code != Some(SSH_FAILURE) {
    return None;
  }
  let text = output.to_lowercase();
  let has = |needle: &str| text.contains(needle);
  let message = if has("connection refused") {
    format!("{host} refused the connection. Switch on Remote Login in System Settings > General > Sharing on that Mac.")
  } else if has("permission denied") || has("authentication failed") {
    format!("{host} rejected the login for {user}. Check the account name and the password or key.")
  } else if has("host key verification failed") || has("remote host identification has changed") {
    format!("The identity of {host} could not be verified, so the connection was stopped.")
  } else if has("could not resolve hostname") || has("no route to host") || has("timed out") || has("network is unreachable") {
    format!("{host} could not be reached. Check the address and that both Macs are on the same network.")
  } else if has("connection closed") || has("closed by remote host") || has("connection reset") || has("broken pipe") {
    format!("The connection to {host} was dropped.")
  } else {
    format!("The connection to {host} ended unexpectedly.")
  };
  Some(message)
}
