//! The mini picker's menus.
//!
//! - [`context`]: right-click anywhere on the window, or the header's menu button. Always on
//!   Top (left out on Wayland, where the desktop ignores it) and Show Opacity are view state;
//!   Show Magnifier is the `pick.magnifier` setting ([`crate::pick::magnifier_item`]);
//!   the color format is chosen in the value entry's dropdown ([`super::adjust`]). Full Window
//!   runs
//!   `app.mode { tool: pick, mode: full }`, as the header's expand button does; Open Snap and
//!   Open Ruler run `app.open`. Preferences waits for its window and is shown disabled.
//! - [`swatch`]: right-click on a palette color: Use Color (`pick.set`), Rename… (in place, then
//!   `palette.color.rename`), Move to Palette (`palette.color.move`), Set as Active Palette
//!   (`palette.activate`, on a palette that is not active) and Remove (`palette.color.remove`).
//!   A "Recent colors" color has only Use Color, Add to Palette (`palette.color.add` into
//!   another palette) and Remove: that palette fills itself.

use anchan_ui_kit::widgets::Menu;
use serde_json::json;

use super::{MiniState, Rename, SwatchTarget, set_on_top};
use crate::dispatch::Cx;
use crate::palette_tray;

/// The context menu's labels.
pub const ALWAYS_ON_TOP: &str = "Always on Top";
pub const SHOW_OPACITY: &str = "Show Opacity";
pub const FULL_WINDOW: &str = "Full Window";
pub const OPEN_SNAP: &str = "Open Snap";
pub const OPEN_RULER: &str = "Open Ruler";
pub const PREFERENCES: &str = "Preferences";

/// The swatch menu's labels.
pub const USE_COLOR: &str = "Use Color";
pub const RENAME: &str = "Rename…";
pub const MOVE_TO: &str = "Move to Palette";
pub const SET_ACTIVE: &str = "Set as Active Palette";
pub const REMOVE: &str = "Remove";
/// The swatch menu's copy into another palette, for "Recent colors".
pub const ADD_TO: &str = "Add to Palette";

/// The context menu.
pub fn context(m: &mut Menu<'_, '_>, cx: &mut Cx, state: &mut MiniState) {
    if !state.level_ignored {
        let mut on_top = state.on_top;
        if m.check(ALWAYS_ON_TOP, &mut on_top, None).clicked() {
            let ui = m.ui();
            set_on_top(ui, state, on_top);
        }
    }
    let _ = m.check(SHOW_OPACITY, &mut state.show_opacity, None);
    crate::pick::magnifier_item(m, cx);
    m.separator();
    if m.item(FULL_WINDOW, None).clicked() {
        let _ = cx.run("app.mode", json!({ "tool": "pick", "mode": "full" }));
    }
    if m.item(OPEN_SNAP, None).clicked() {
        let _ = cx.run("app.open", json!({ "tool": "snap" }));
    }
    if m.item(OPEN_RULER, None).clicked() {
        let _ = cx.run("app.open", json!({ "tool": "ruler" }));
    }
    m.separator();
    // The Preferences window is its own story; until then the entry shows where it will be.
    m.ui().disable();
    let _ = m.item(PREFERENCES, None);
}

/// The swatch menu for one palette color.
pub fn swatch(m: &mut Menu<'_, '_>, cx: &mut Cx, state: &mut MiniState, target: &SwatchTarget) {
    if m.item(USE_COLOR, None).clicked() {
        let _ = cx.run("pick.set", json!({ "value": target.hex }));
    }
    if target.recent {
        recent_items(m, cx, target);
        return;
    }
    if m.item(RENAME, None).clicked() {
        let name = cx
            .query("palette.get", json!({ "name": target.palette }))
            .ok()
            .and_then(|p| {
                p.get("colors")?
                    .get(target.index)?
                    .get("name")?
                    .as_str()
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        state.rename = Some(Rename {
            target: target.clone(),
            text: name,
        });
        // The editor sits on the palette's card: make sure the card shows, expanded.
        state.tab = 1;
        state.search.clear();
    }
    let palettes = palette_tray::list(cx, None);
    let others: Vec<&str> = palettes
        .iter()
        .filter(|p| !p.auto && !p.name.eq_ignore_ascii_case(&target.palette))
        .map(|p| p.name.as_str())
        .collect();
    if !others.is_empty() {
        let to = m
            .submenu(MOVE_TO, |m| {
                let mut to = None;
                for name in &others {
                    if m.item(name, None).clicked() {
                        to = Some(*name);
                    }
                }
                to
            })
            .flatten();
        if let Some(to) = to {
            let _ = cx.run(
                "palette.color.move",
                json!({ "palette": target.palette, "index": target.index, "to_palette": to }),
            );
            m.ui().close();
        }
    }
    let active = palettes
        .iter()
        .any(|p| p.active && p.name.eq_ignore_ascii_case(&target.palette));
    if !active {
        m.separator();
        if m.item(SET_ACTIVE, None).clicked() {
            let _ = cx.run("palette.activate", json!({ "name": target.palette }));
        }
    }
    m.separator();
    if m.item(REMOVE, None).clicked() {
        let _ = cx.run(
            "palette.color.remove",
            json!({ "palette": target.palette, "index": target.index }),
        );
    }
}

/// The rest of the swatch menu for a "Recent colors" color: Add to Palette and Remove.
fn recent_items(m: &mut Menu<'_, '_>, cx: &mut Cx, target: &SwatchTarget) {
    let palettes = palette_tray::list(cx, None);
    let others: Vec<&str> = palettes
        .iter()
        .filter(|p| !p.auto)
        .map(|p| p.name.as_str())
        .collect();
    if !others.is_empty() {
        let to = m
            .submenu(ADD_TO, |m| {
                let mut to = None;
                for name in &others {
                    if m.item(name, None).clicked() {
                        to = Some(*name);
                    }
                }
                to
            })
            .flatten();
        if let Some(to) = to {
            let _ = cx.run(
                "palette.color.add",
                json!({ "palette": to, "color": target.hex }),
            );
            m.ui().close();
        }
    }
    m.separator();
    if m.item(REMOVE, None).clicked() {
        let _ = cx.run(
            "palette.color.remove",
            json!({ "palette": target.palette, "index": target.index }),
        );
    }
}
