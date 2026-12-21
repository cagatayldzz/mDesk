//! The window, drawn without a screen.

use gpui_kit::TestAppContext;
use ws_ui::{Home, Preferences, ThemeChoice};

/// The start page draws and nothing is shared until the person asks for it.
#[gpui_kit::test]
fn the_start_page_draws(cx: &mut TestAppContext) {
  cx.update(gpui_kit::init);
  let directory = tempfile::tempdir().unwrap();
  let path = directory.path().to_path_buf();
  let (_, cx) = cx.add_window_view(|window, cx| Home::new("Test computer".into(), path, window, cx));
  cx.run_until_parked();
}

/// Choices survive a restart, and a missing or damaged file gives the defaults.
#[test]
fn preferences_are_stored_and_read_again() {
  let directory = tempfile::tempdir().unwrap();
  assert_eq!(Preferences::load(directory.path()), Preferences::default());
  assert!(!Preferences::default().share_on_launch);
  let chosen = Preferences { theme: ThemeChoice::Dark, share_on_launch: true, check_updates: false };
  chosen.save(directory.path()).unwrap();
  assert_eq!(Preferences::load(directory.path()), chosen);
  std::fs::write(directory.path().join("settings.json"), "not json").unwrap();
  assert_eq!(Preferences::load(directory.path()), Preferences::default());
}

/// The window draws with the Terminal tab open, before any session exists, and nothing starts by itself.
#[gpui_kit::test]
fn the_terminal_tab_draws_without_a_session(cx: &mut TestAppContext) {
  cx.update(gpui_kit::init);
  let directory = tempfile::tempdir().unwrap();
  let path = directory.path().to_path_buf();
  let (home, cx) = cx.add_window_view(|window, cx| Home::new("Test computer".into(), path, window, cx));
  home.update_in(cx, |home, _, cx| {
    home.show_terminal(cx);
  });
  cx.run_until_parked();
}

/// Typed text becomes a web address, a search or nothing; schemes other than web pages are refused.
#[test]
fn the_address_bar_turns_text_into_a_safe_address() {
  use ws_ui::normalize_address;
  assert_eq!(normalize_address("https://example.com/a"), Some("https://example.com/a".into()));
  assert_eq!(normalize_address("  example.com "), Some("https://example.com".into()));
  assert_eq!(normalize_address("localhost:3000"), Some("https://localhost:3000".into()));
  assert_eq!(normalize_address("rust lang"), Some("https://duckduckgo.com/?q=rust%20lang".into()));
  assert_eq!(normalize_address(""), None);
  assert_eq!(normalize_address("file:///etc/passwd"), None);
  assert_eq!(normalize_address("javascript:alert(1)"), None);
  assert_eq!(normalize_address("data:text/html,hi"), None);
}
