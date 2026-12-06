//! Integration tests for anchan-ui. Each area is a module in `tests/ui/`.

// The shared helpers in `support` fail the test the same way a `#[test]` body does.
#![allow(clippy::unwrap_used, clippy::panic)]

#[path = "ui/support.rs"]
mod support;

#[path = "ui/snap_support.rs"]
mod snap_support;

#[path = "ui/shell.rs"]
mod shell;

#[path = "ui/snap_start.rs"]
mod snap_start;

#[path = "ui/snap_stage.rs"]
mod snap_stage;

#[path = "ui/ruler.rs"]
mod ruler;

#[path = "ui/pick_editor.rs"]
mod pick_editor;

#[path = "ui/loupe.rs"]
mod loupe;

#[path = "ui/ruler_draw.rs"]
mod ruler_draw;

#[path = "ui/ruler_blur.rs"]
mod ruler_blur;

#[path = "ui/snap_style.rs"]
mod snap_style;

#[path = "ui/formats.rs"]
mod formats;

#[path = "ui/ruler_menu.rs"]
mod ruler_menu;

#[path = "ui/palettes.rs"]
mod palettes;

#[path = "ui/mini.rs"]
mod mini;

#[path = "ui/snap_frame.rs"]
mod snap_frame;

#[path = "ui/snap_output.rs"]
mod snap_output;

#[path = "ui/ruler_settings.rs"]
mod ruler_settings;

#[path = "ui/windows.rs"]
mod windows;

#[path = "ui/window_chrome.rs"]
mod window_chrome;

#[path = "ui/snap_perf.rs"]
mod snap_perf;
#[path = "ui/window_grab.rs"]
mod window_grab;

#[path = "ui/select.rs"]
mod select;

#[path = "ui/snap_mini.rs"]
mod snap_mini;
