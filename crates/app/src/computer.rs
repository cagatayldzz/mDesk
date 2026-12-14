//! Facts about this computer.

use std::process::Command;

/// The name the person gave this Mac, or a plain fallback when macOS does not tell.
pub(crate) fn name() -> String {
  Command::new("/usr/sbin/scutil")
    .args(["--get", "ComputerName"])
    .output()
    .ok()
    .filter(|output| output.status.success())
    .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
    .filter(|name| !name.is_empty())
    .unwrap_or_else(|| "This Mac".to_string())
}
