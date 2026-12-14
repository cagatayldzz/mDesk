//! The app's self-update: finds the latest GitHub release, downloads it, verifies it (SHA-256, code signature, Gatekeeper and
//! developer team), swaps the app bundle and relaunches it. macOS only. Never depends on the interface.

pub mod archive;
mod install;
mod launch;
mod process;
mod release;
mod version;

pub use install::{
  bundle_of, check_team, current_app_bundle, discard, failed_version, install, prepare, previous_app, remove_stale_staging, team_identifier,
  verify_download, Stage, Staged, STALE_AFTER, SWAP_SCRIPT,
};
pub use launch::{begin_launch, finish_launch, launch_marker};
pub use release::{check, checksum_for, parse_release, repository_slug, Release};
pub use version::is_newer;

use std::fmt;

/// A failed update step with a message that is safe to show to the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateError(String);

/// Creating diagnostics.
impl UpdateError {
  /// Create an updater diagnostic suitable for display in settings.
  pub(crate) fn new(message: impl Into<String>) -> Self {
    Self(message.into())
  }
}

/// Showing the diagnostic.
impl fmt::Display for UpdateError {
  /// Write the message as it is.
  fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    formatter.write_str(&self.0)
  }
}

/// A standard error.
impl std::error::Error for UpdateError {}
