//! The app's light and dark colors. The palettes follow the GitHub Default editor themes
//! (https://github.com/primer/github-vscode-theme).

use crate::preferences::ThemeChoice;
use gpui_kit::{
  component::{ActiveTheme as _, Theme, ThemeMode},
  *,
};

/// The colors of one appearance.
#[derive(Clone, Copy)]
pub(crate) struct Colors {
  /// The main area.
  pub background: Hsla,
  pub text: Hsla,
  pub text_secondary: Hsla,
  /// A slightly raised surface.
  pub surface_alt: Hsla,
  /// Popovers and menus.
  pub widget: Hsla,
  pub border: Hsla,
  /// The title bar and the settings menu.
  pub rail: Hsla,
  /// The fill of the chosen row.
  pub chosen: Hsla,
  /// The row under the pointer.
  pub hover: Hsla,
  /// The track of a switch that is off.
  pub track: Hsla,
  /// Selection controls and badges.
  pub accent: Hsla,
  pub accent_hover: Hsla,
  /// Text drawn on the accent color.
  pub on_accent: Hsla,
  pub primary_button: Hsla,
  pub primary_button_hover: Hsla,
  pub secondary_button: Hsla,
  pub secondary_button_hover: Hsla,
  pub success: Hsla,
  pub danger: Hsla,
  pub warning: Hsla,
  pub link: Hsla,
}

/// Convert an RGB palette entry to the color representation used by the theme.
fn hex(value: u32) -> Hsla {
  rgb(value).into()
}

/// The two palettes.
impl Colors {
  /// The palette of the dark appearance.
  fn dark() -> Self {
    Self {
      background: hex(0x0d1117),
      text: hex(0xe6edf3),
      text_secondary: hex(0x7d8590),
      surface_alt: hex(0x151b23),
      widget: hex(0x161b22),
      border: hex(0x30363d),
      rail: hex(0x0d1117),
      chosen: rgba(0x6e768166).into(),
      hover: rgba(0x6e76811a).into(),
      track: hex(0x212830),
      accent: hex(0x1f6feb),
      accent_hover: hex(0x1c62d2),
      on_accent: hex(0xffffff),
      primary_button: hex(0x238636),
      primary_button_hover: hex(0x2ea043),
      secondary_button: hex(0x282e33),
      secondary_button_hover: hex(0x30363d),
      success: hex(0x3fb950),
      danger: hex(0xf85149),
      warning: hex(0xd29922),
      link: hex(0x2f81f7),
    }
  }

  /// The palette of the light appearance.
  fn light() -> Self {
    Self {
      background: hex(0xffffff),
      text: hex(0x1f2328),
      text_secondary: hex(0x656d76),
      surface_alt: hex(0xf6f8fa),
      widget: hex(0xffffff),
      border: hex(0xd0d7de),
      rail: hex(0xffffff),
      chosen: rgba(0xafb8c133).into(),
      hover: rgba(0xeaeef280).into(),
      track: hex(0xd1d9e0),
      accent: hex(0x0969da),
      accent_hover: hex(0x0759bd),
      on_accent: hex(0xffffff),
      primary_button: hex(0x1f883d),
      primary_button_hover: hex(0x1a7f37),
      secondary_button: hex(0xebecf0),
      secondary_button_hover: hex(0xf3f4f6),
      success: hex(0x1a7f37),
      danger: hex(0xcf222e),
      warning: hex(0x9a6700),
      link: hex(0x0969da),
    }
  }
}

/// The colors of the appearance that is showing.
pub(crate) fn colors(cx: &App) -> Colors {
  if cx.theme().is_dark() {
    Colors::dark()
  } else {
    Colors::light()
  }
}

/// Applies the chosen appearance (the system's, unless the person picked one) with the app's colors.
pub(crate) fn apply(choice: ThemeChoice, window: &mut Window, cx: &mut App) {
  match choice {
    ThemeChoice::System => Theme::sync_system_appearance(Some(window), cx),
    ThemeChoice::Light => Theme::change(ThemeMode::Light, Some(window), cx),
    ThemeChoice::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
  }
  let c = colors(cx);
  Theme::update(cx, |theme| {
    theme.radius = px(6.);
    theme.radius_lg = px(10.);
    let colors = &mut theme.colors;
    colors.background = c.background;
    colors.foreground = c.text;
    colors.border = c.border;
    colors.input = c.border;
    colors.title_bar = c.rail;
    colors.title_bar_border = c.border;
    colors.popover = c.widget;
    colors.popover_foreground = c.text;
    colors.muted = c.surface_alt;
    colors.muted_foreground = c.text_secondary;
    colors.secondary = c.surface_alt;
    colors.secondary_foreground = c.text;
    colors.accent = c.chosen;
    colors.accent_foreground = c.text;
    colors.switch = c.track;
    colors.primary = c.accent;
    colors.primary_hover = c.accent_hover;
    colors.primary_active = c.accent;
    colors.primary_foreground = c.on_accent;
    colors.button_primary = c.primary_button;
    colors.button_primary_hover = c.primary_button_hover;
    colors.button_primary_active = c.primary_button;
    colors.button_primary_foreground = c.on_accent;
    colors.button_secondary = c.secondary_button;
    colors.button_secondary_hover = c.secondary_button_hover;
    colors.button_secondary_active = c.chosen;
    colors.button_secondary_foreground = c.text;
    colors.ring = c.accent;
    colors.link = c.link;
    colors.success = c.success;
    colors.danger = c.danger;
    colors.warning = c.warning;
  });
  window.refresh();
}
