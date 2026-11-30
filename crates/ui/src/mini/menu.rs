//! The mini picker's menus.
//!
//! - [`context`]: right-click anywhere on the window, or the header's menu button. Always on
//!   Top and Show Opacity are view state; Color Format picks the format of the value entry and
//!   lists every format with the current color written in it (`pick.format.list`); Open Full
//!   Window runs `app.open { tool: pick }`; Paste Color runs `pick.paste`. Preferences waits for
//!   its window and is shown disabled.
//! - [`swatch`]: right-click on a palette color: Use Color (`pick.set`), Rename… (in place, then
//!   `palette.color.rename`), Move to Palette (`palette.color.move`), Set as Active Palette
//!   (`palette.activate`, on a palette that is not active) and Remove (`palette.color.remove`).

use egui::RichText;
use serde_json::{Value, json};
use shade_ui_kit::widgets::Menu;

use super::{MiniState, Rename, SwatchTarget, set_on_top};
use crate::dispatch::Cx;
use crate::pick::formats;

/// The context menu's labels.
pub const ALWAYS_ON_TOP: &str = "Always on Top";
pub const SHOW_OPACITY: &str = "Show Opacity";
pub const COLOR_FORMAT: &str = "Color Format";
pub const OPEN_FULL: &str = "Open Full Window";
pub const PASTE: &str = "Paste Color";
pub const PREFERENCES: &str = "Preferences";

/// The note under Always on Top where the desktop decides the window level itself.
pub const ON_TOP_NOTE: &str = "On GNOME: Alt+Space, then Always on Top";

/// The swatch menu's labels.
pub const USE_COLOR: &str = "Use Color";
pub const RENAME: &str = "Rename…";
pub const MOVE_TO: &str = "Move to Palette";
pub const SET_ACTIVE: &str = "Set as Active Palette";
pub const REMOVE: &str = "Remove";

/// The context menu.
pub fn context(m: &mut Menu<'_, '_>, cx: &mut Cx, state: &mut MiniState) {
    let t = cx.tokens;
    let mut on_top = state.on_top;
    if m.check(ALWAYS_ON_TOP, &mut on_top, None).clicked() {
        let ui = m.ui();
        set_on_top(ui, state, on_top);
    }
    if cfg!(target_os = "linux") {
        // GNOME on Wayland ignores the window level a client asks for: the window menu is the
        // way, and egui cannot open it, so the menu names the shortcut that does.
        let pad = 6.0 * t.spacing.grid;
        m.ui().horizontal(|ui| {
            ui.add_space(pad);
            ui.label(
                RichText::new(ON_TOP_NOTE)
                    .size(t.type_scale.caption)
                    .color(t.colors.fg_dim),
            );
        });
    }
    let _ = m.check(SHOW_OPACITY, &mut state.show_opacity, None);
    let all = formats::formats(cx);
    let chosen = m
        .submenu(COLOR_FORMAT, |m| {
            let mut chosen = None;
            for f in &all {
                if m.radio(&f.text, f.id == state.format, None).clicked() {
                    chosen = Some(f.id.clone());
                }
            }
            chosen
        })
        .flatten();
    if let Some(id) = chosen {
        state.format = id;
        state.draft = None;
        m.ui().close();
    }
    m.separator();
    if m.item(OPEN_FULL, None).clicked() {
        let _ = cx.run("app.open", json!({ "tool": "pick" }));
    }
    if m.item(PASTE, None).clicked() {
        let _ = cx.run("pick.paste", json!({}));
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
    let list = super::palette_list(cx, "");
    let others: Vec<String> = list
        .get("palettes")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter(|p| p.get("auto").is_none_or(Value::is_null))
                .filter_map(|p| p.get("name").and_then(Value::as_str))
                .filter(|n| !n.eq_ignore_ascii_case(&target.palette))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if !others.is_empty() {
        let to = m
            .submenu(MOVE_TO, |m| {
                let mut to = None;
                for name in &others {
                    if m.item(name, None).clicked() {
                        to = Some(name.clone());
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
    let active = super::active_name(&list).is_some_and(|a| a.eq_ignore_ascii_case(&target.palette));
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
