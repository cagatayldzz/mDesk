//! The application: startup, window and key bindings. The desktop executable only calls [`run`].

use gpui_kit::*;

/// Starts the application and runs it until it quits.
pub fn run() {
  let app = gpui_kit::application().with_assets(gpui_kit_assets::Assets);
  app.run(|cx| {
    // The kit is initialized once, before any of its components exist.
    gpui_kit::init(cx);
    cx.activate(true);
    let opening = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| ws_ui::Home));
    // A failure to open the only window leaves nothing to use, so the app quits.
    cx.spawn(async move |cx| {
      if let Err(error) = opening.await {
        eprintln!("Could not open the window: {error}");
        cx.update(|cx| cx.quit());
      }
    })
    .detach();
  });
}
