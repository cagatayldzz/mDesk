//! Interface views built with GPUI Kit.

use gpui_kit::*;

/// The window's only view while the features are being built.
pub struct Home;

/// Draw the product's name in the middle of the window.
impl Render for Home {
  /// Build the placeholder content.
  fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
    div().size_full().flex().items_center().justify_center().child(ws_product::NAME)
  }
}
