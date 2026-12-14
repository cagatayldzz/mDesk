//! The launch marker. It appears when the app starts and is removed once the window has stayed up, which is how the installer of
//! an update tells a version that works from one that does not.

use std::{fs, path::PathBuf};

/// The marker file in the data directory.
pub fn launch_marker() -> PathBuf {
  ws_product::data_dir().join("launching")
}

/// Leaves the marker behind. Best effort: a folder that cannot be written costs the rollback, never the launch.
pub fn begin_launch() {
  let marker = launch_marker();
  if let Some(folder) = marker.parent() {
    let _ = fs::create_dir_all(folder);
  }
  let _ = fs::write(marker, "1");
}

/// Marks the launch as finished.
pub fn finish_launch() {
  let _ = fs::remove_file(launch_marker());
}
