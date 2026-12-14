//! Interface views built with GPUI Kit.

mod home;
mod sharing;
mod viewing;

use gpui_kit::*;

actions!(app, [Quit, Disconnect]);

pub use home::Home;
