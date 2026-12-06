//! Integration tests for anchan-engine: the built-in registry as a whole. Each area is a module
//! in `tests/engine/`; `support` holds the helpers they share.

#[path = "engine/support.rs"]
mod support;

#[path = "engine/catalogue.rs"]
mod catalogue;
#[path = "engine/contract.rs"]
mod contract;
#[path = "engine/keymap.rs"]
mod keymap;
#[path = "engine/loupe.rs"]
mod loupe;
#[path = "engine/palette.rs"]
mod palette;
#[path = "engine/pick.rs"]
mod pick;
#[path = "engine/platform.rs"]
mod platform;
#[path = "engine/ruler.rs"]
mod ruler;
#[path = "engine/ruler_blur.rs"]
mod ruler_blur;
#[path = "engine/snap.rs"]
mod snap;
#[path = "engine/snap_annot.rs"]
mod snap_annot;
#[path = "engine/snap_frame.rs"]
mod snap_frame;
#[path = "engine/snap_output.rs"]
mod snap_output;
#[path = "engine/snap_preview.rs"]
mod snap_preview;
#[path = "engine/snap_select.rs"]
mod snap_select;
