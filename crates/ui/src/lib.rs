//! The egui/eframe frontend for every platform.
//!
//! - [`app`]: [`AnchanApp`], the eframe app: the session, a window per tool, tokens, quitting.
//! - [`dispatch`]: the only path to `Session::execute` ([`Cx::run`]), toasts and the busy state.
//! - [`keys`]: key presses through the engine keymap.
//! - [`grab`]: moving and resizing a window through the compositor.
//! - [`screen`] and [`shell`]: the [`Screen`] trait and the shared shell that lays it out.
//! - [`mode`]: the main window's full and mini sizes and the button that swaps them.
//! - The tools: [`pick`] (screen, stage, adjust, formats, library), [`palette_tray`], [`mini`],
//!   [`snap`], [`ruler`], and [`loupe`] and [`select`] (full-screen over a frozen desktop,
//!   sharing [`magnifier`] and [`monitor`]).
//!
//! The UI is thin: nothing here touches the platform, files or color math. It reads the
//! session and runs commands.
#![forbid(unsafe_code)]

pub mod app;
pub mod dispatch;
pub mod grab;
pub mod keys;
pub mod loupe;
pub mod magnifier;
pub mod mini;
pub mod mode;
pub mod monitor;
pub mod palette_tray;
pub mod pick;
pub mod ruler;
pub mod screen;
pub mod select;
pub mod shell;
pub mod snap;

pub use app::{AnchanApp, Window};
pub use dispatch::{Cx, Dispatcher, Run, Ticket};
pub use screen::{RailItem, Screen};

// The UI stack, re-exported so the shell and screens share one version of each.
pub use anchan_ui_kit as kit;
pub use eframe;
pub use egui;
