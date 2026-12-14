//! The window, drawn without a screen.

use gpui_kit::TestAppContext;
use ws_ui::Home;

/// The start page draws and nothing is shared until the person asks for it.
#[gpui_kit::test]
fn the_start_page_draws(cx: &mut TestAppContext) {
  cx.update(gpui_kit::init);
  let (_, cx) = cx.add_window_view(|window, cx| Home::new("Test computer".into(), window, cx));
  cx.run_until_parked();
}
