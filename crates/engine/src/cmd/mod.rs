//! The built-in command areas, one file each (`cmd/<area>.rs`).
//!
//! Each area file exports `pub(crate) static COMMANDS: &[CommandSpec]`. Adding an area is its
//! `mod` line plus its `COMMANDS` in [`AREAS`]. The modules are declared plainly, not by a
//! macro, so `cargo fmt` reaches them.

use crate::spec::CommandSpec;

pub(crate) mod app;
pub(crate) mod loupe;
pub(crate) mod palette;
pub(crate) mod pick;
pub(crate) mod ruler;
pub(crate) mod settings;
pub(crate) mod snap;
pub(crate) mod snap_annot;
pub(crate) mod snap_frame;
pub(crate) mod snap_output;
pub(crate) mod snap_select;

/// Every built-in area's commands, in registration order.
const AREAS: &[&[CommandSpec]] = &[
    app::COMMANDS,
    pick::COMMANDS,
    loupe::COMMANDS,
    palette::COMMANDS,
    settings::COMMANDS,
    ruler::COMMANDS,
    snap::COMMANDS,
    snap_select::COMMANDS,
    snap_frame::COMMANDS,
    snap_annot::COMMANDS,
    snap_output::COMMANDS,
];

/// Every built-in command, area by area.
pub(crate) fn all() -> impl Iterator<Item = &'static CommandSpec> {
    AREAS.iter().flat_map(|area| area.iter())
}
