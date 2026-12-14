//! The application: startup, window and key bindings. The desktop executable only calls [`run`].

mod computer;

use gpui_kit::*;
use ws_ui::{Disconnect, Home, Quit};

/// Starts the application and runs it until it quits.
pub fn run() {
  let app = gpui_kit::application().with_assets(gpui_kit_assets::Assets);
  app.run(|cx| {
    // The kit is initialized once, before any of its components exist.
    gpui_kit::init(cx);
    cx.activate(true);
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None), KeyBinding::new("cmd-w", Disconnect, None)]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus(vec![Menu { name: ws_product::NAME.into(), items: vec![MenuItem::action("Quit", Quit)], disabled: false }]);
    // Sharing must never continue without a window that shows it.
    cx.on_window_closed(|cx, _| cx.quit()).detach();
    let options = WindowOptions {
      window_bounds: Some(WindowBounds::centered(None, size(px(960.), px(640.)), cx)),
      titlebar: Some(TitlebarOptions { title: Some(ws_product::NAME.into()), ..Default::default() }),
      ..Default::default()
    };
    let name = computer::name();
    let opening = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| Home::new(name, window, cx)));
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
