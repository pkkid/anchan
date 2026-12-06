//! Integration tests for anchan-color. Each area is a module in `tests/color/`.

#[path = "color/support.rs"]
mod support;

#[path = "color/convert.rs"]
mod convert;
#[path = "color/edit.rs"]
mod edit;
#[path = "color/format.rs"]
mod format;
#[path = "color/gamut.rs"]
mod gamut;
#[path = "color/harmony.rs"]
mod harmony;
#[path = "color/names.rs"]
mod names;
#[path = "color/palette.rs"]
mod palette;
#[path = "color/parse.rs"]
mod parse;
#[path = "color/tints.rs"]
mod tints;
