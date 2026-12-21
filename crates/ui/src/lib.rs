//! Interface views built with GPUI Kit.

mod browser;
mod chat;
mod components;
mod home;
mod preferences;
mod settings;
mod sharing;
mod terminal;
mod theme;
mod updates;
mod viewing;

use gpui_kit::*;

actions!(app, [Quit, Disconnect, OpenSettings]);

pub use browser::normalize_address;
pub use home::{Home, TOOLBAR_HEIGHT};
pub use preferences::{Preferences, ThemeChoice};
