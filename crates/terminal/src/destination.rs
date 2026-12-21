//! Where a terminal session runs.

use std::fmt;

/// The place a session's commands run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
  /// The shell of the person using this Mac.
  ThisMac,
  /// Another Mac, reached with the system SSH client.
  Remote {
    /// The account on the other Mac.
    user: String,
    /// The name or address of the other Mac.
    host: String,
  },
}

/// A user or host that cannot be handed to SSH safely.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidDestination(pub &'static str);

/// Shows the reason in the interface.
impl fmt::Display for InvalidDestination {
  /// Writes the reason.
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    formatter.write_str(self.0)
  }
}

/// Building and describing destinations.
impl Destination {
  /// A remote destination, after checking that neither part can act as an SSH option or a second target.
  pub fn remote(user: &str, host: &str) -> Result<Self, InvalidDestination> {
    let (user, host) = (user.trim(), host.trim());
    if user.is_empty() {
      return Err(InvalidDestination("Enter the account name on the other Mac"));
    }
    if host.is_empty() {
      return Err(InvalidDestination("Enter the name or address of the other Mac"));
    }
    // A leading dash would be read as an option, and whitespace or "@" would change what is being connected to.
    let unsafe_part = |part: &str| part.starts_with('-') || part.chars().any(|c| c.is_whitespace() || c.is_control() || c == '@');
    if unsafe_part(user) || unsafe_part(host) {
      return Err(InvalidDestination("The account or the address contains characters that cannot be used"));
    }
    Ok(Self::Remote { user: user.to_owned(), host: host.to_owned() })
  }

  /// The label shown for the whole session.
  pub fn label(&self) -> String {
    match self {
      Self::ThisMac => "This Mac".to_owned(),
      Self::Remote { user, host } => format!("{user}@{host}"),
    }
  }
}
