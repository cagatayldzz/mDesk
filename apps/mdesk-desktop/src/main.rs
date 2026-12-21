//! The desktop executable; the application lives in `ws-app`.

// The app is made for Macs only: screen capture, the hardware encoder and the bundle all come from macOS. Building for another
// system stops here with a plain reason instead of failing somewhere inside a dependency.
#[cfg(not(target_os = "macos"))]
compile_error!("This app runs on macOS only.");

/// Pass control to the application crate, which owns startup and window creation.
fn main() {
  ws_app::run();
}
