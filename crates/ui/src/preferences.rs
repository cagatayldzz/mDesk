//! What the person chose in Settings, kept in `settings.json` in the data directory.

use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

/// The file name inside the data directory.
const FILE: &str = "settings.json";

/// The appearance of the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
  /// Follow macOS.
  #[default]
  System,
  Light,
  Dark,
}

/// The stored choices. A missing field has its default, so an older file stays readable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
  /// The appearance.
  pub theme: ThemeChoice,
  /// Switch sharing on when the app opens. Every viewer still has to be allowed.
  pub share_on_launch: bool,
  /// Ask GitHub for a newer release when the app opens.
  pub check_updates: bool,
}

/// What a new installation starts with.
impl Default for Preferences {
  /// Nothing is shared until asked; updates are looked for.
  fn default() -> Self {
    Self { theme: ThemeChoice::System, share_on_launch: false, check_updates: true }
  }
}

/// Reading and writing the file.
impl Preferences {
  /// The stored choices; the defaults when there is no readable file.
  pub fn load(directory: &Path) -> Self {
    fs::read(directory.join(FILE)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
  }

  /// Writes the choices, replacing the file in one step so that a crash cannot leave half of it.
  pub fn save(&self, directory: &Path) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let temporary = directory.join(format!("{FILE}.tmp"));
    fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
    fs::rename(temporary, directory.join(FILE))
  }
}
