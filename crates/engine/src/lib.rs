//! Session, command registry, undo history, keymap, jobs, settings and the palette store.
//!
//! Every surface (UI, CLI, MCP, control channel) changes state only through
//! [`Session::execute`], with a command id from docs/commands.md. See the crate README for how
//! to add a command area.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod cmd;
pub mod config;
pub mod envelope;
pub mod history;
pub mod keymap;
pub mod looks;
pub mod loupe;
pub mod output;
pub mod palettes;
pub mod pick;
pub mod preview;
pub mod registry;
pub mod ruler;
pub mod select;
pub mod session;
pub mod settings;
pub mod snap;
pub mod spec;
pub mod view;

pub use config::Config;
pub use envelope::{Envelope, Failure};
pub use keymap::{Binding, Keymap};
pub use loupe::Loupe;
pub use registry::Registry;
pub use select::{SelectMode, Selection};
pub use session::Session;
pub use settings::{Settings, SettingsMut};
pub use snap::SnapState;
pub use spec::{CmdError, CommandSpec, Context, Disabled, Effect, History, Needs, ParamsSpec};
pub use view::{Mode, Tool, WindowRequest};

/// The platform types [`Session::with_platform`] takes, so a frontend's tests can run a session
/// on a [`Fixture`] (a scripted screen and an in-memory clipboard) without depending on the
/// platform crate themselves.
pub use anchan_platform::{ClipboardData, Fixture, Monitor, MonitorLayout, Platform};
/// What [`Session::sync_ruler_blur`] takes and the region of a ruler blur request, so the
/// frontend and its tests name no platform type themselves.
pub use anchan_platform::{NativeWindow, RegionRect, raw_window_handle};
