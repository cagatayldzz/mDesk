//! The application: startup, window and key bindings. The desktop executable only calls [`run`].

mod computer;

use gpui_kit::*;
use std::time::Duration;
use ws_ui::{Disconnect, Home, OpenSettings, Quit, TOOLBAR_HEIGHT};

/// A window that stayed up this long counts as a successful start.
const LAUNCH_SETTLE: Duration = Duration::from_secs(5);

/// Starts the application and runs it until it quits.
pub fn run() {
  // The installer of an update watches this marker to undo a version that does not start. Development builds are never updated.
  if !cfg!(debug_assertions) {
    ws_updater::begin_launch();
  }
  let app = gpui_kit::application().with_assets(gpui_kit_assets::AllAssets);
  app.run(|cx| {
    // The kit is initialized once, before any of its components exist.
    gpui_kit::init(cx);
    cx.activate(true);
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None), KeyBinding::new("cmd-w", Disconnect, None), KeyBinding::new("cmd-,", OpenSettings, None)]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus(vec![Menu { name: ws_product::NAME.into(), items: vec![MenuItem::action("Quit", Quit)], disabled: false }]);
    // Sharing must never continue without a window that shows it.
    cx.on_window_closed(|cx, _| {
      // Closing on purpose is not a failed start.
      ws_updater::finish_launch();
      cx.quit()
    })
    .detach();
    let options = WindowOptions {
      window_bounds: Some(WindowBounds::centered(None, size(px(960.), px(640.)), cx)),
      // The window buttons sit in the middle of the taller band.
      titlebar: Some(TitlebarOptions {
        title: Some(ws_product::NAME.into()),
        traffic_light_position: Some(point(px(18.), TOOLBAR_HEIGHT / 2. - px(6.))),
        ..gpui_kit::component::TitleBar::title_bar_options()
      }),
      ..Default::default()
    };
    let name = computer::name();
    let opening = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| Home::new(name, ws_product::data_dir(), window, cx)));
    // A failure to open the only window leaves nothing to use, so the app quits.
    cx.spawn(async move |cx| {
      if let Err(error) = opening.await {
        eprintln!("Could not open the window: {error}");
        cx.update(|cx| cx.quit());
        return;
      }
      cx.background_executor().timer(LAUNCH_SETTLE).await;
      ws_updater::finish_launch();
    })
    .detach();
  });
}
