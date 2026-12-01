//! The built-in command areas, one file each (`cmd/<area>.rs`).
//!
//! Adding an area is one line: put its name in the `areas!` list below. The macro declares the
//! module and adds its `COMMANDS` to the registry. Each area file exports
//! `pub(crate) static COMMANDS: &[CommandSpec]`.

use crate::spec::CommandSpec;

macro_rules! areas {
    ($($area:ident),* $(,)?) => {
        $(pub(crate) mod $area;)*

        /// Every built-in area's commands, in registration order.
        const AREAS: &[&[CommandSpec]] = &[$($area::COMMANDS),*];
    };
}

areas! {
    app,
    pick,
    loupe,
    palette,
    settings,
    ruler,
    snap,
    snap_select,
    snap_frame,
    snap_annot,
    snap_output,
}

/// Every built-in command, area by area.
pub(crate) fn all() -> impl Iterator<Item = &'static CommandSpec> {
    AREAS.iter().flat_map(|area| area.iter())
}
