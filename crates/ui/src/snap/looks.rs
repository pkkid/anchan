//! Looks at the top of the Frame tab: a card per saved Look (a click applies it), "Save
//! current" (asks before replacing a Look of the same name), Delete… on a card's right-click
//! menu (asks first: Looks have no undo), and the Look new screenshots start with.
//!
//! Everything goes through `snap.look.*` and `settings.set snap.default_look`; the list comes
//! from `snap.look.list`. A card is marked when its frame is the document's frame. The view
//! state (the name being typed, the open dialog) lives in egui memory.

use anchan_core::ErrorCode;
use anchan_ui_kit::Tokens;
use anchan_ui_kit::widgets::menu::{Dropdown, context};
use anchan_ui_kit::widgets::{AlertDialog, Appearance, Button, Card, Entry, Row};
use egui::{
    Align, CornerRadius, Id, Key, Layout, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo,
};
use serde_json::{Value, json};

use super::controls::{caption, note};
use super::frame::{name_text, paint_miniature, read};
use crate::dispatch::{Cx, Run};

/// The setting naming the Look new screenshots start with.
pub const DEFAULT_LOOK: &str = "snap.default_look";

/// A Look card's tile.
const TILE: Vec2 = Vec2::new(68.0, 48.0);

/// One saved Look.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub name: String,
    pub frame: Value,
}

/// The saved Looks and the default's name (empty for none), from `snap.look.list`.
pub fn list(cx: &mut Cx) -> (Vec<Look>, String) {
    let v = cx.query("snap.look.list", json!({})).unwrap_or_default();
    let looks = v
        .get("looks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|l| {
            Some(Look {
                name: l.get("name")?.as_str()?.to_owned(),
                frame: l.get("frame").cloned().unwrap_or_default(),
            })
        })
        .collect();
    let default = v
        .get("default_look")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    (looks, default)
}

/// The first free "Look N" name.
pub fn free_name(looks: &[Look]) -> String {
    (looks.len() + 1..)
        .map(|n| format!("Look {n}"))
        .find(|name| !looks.iter().any(|l| l.name.eq_ignore_ascii_case(name)))
        .unwrap_or_else(|| "Look".into())
}

/// The view state: the name being typed and the open dialog.
#[derive(Debug, Clone, Default, PartialEq)]
struct LooksState {
    /// "Save current" is open with this draft name (empty: the hint, a free "Look N").
    saving: Option<String>,
    /// The replace dialog is open for this name.
    replacing: Option<String>,
    /// The delete dialog is open for this name.
    deleting: Option<String>,
    /// The name entry takes focus on the next frame.
    focus: bool,
}

/// Where [`LooksState`] lives in egui memory.
fn state_id() -> Id {
    Id::unique("anchan-snap-looks")
}

/// Draws the Looks section.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let mut state: LooksState = ui.data(|d| d.get_temp(state_id())).unwrap_or_default();
    let (looks, default) = list(cx);
    let current = read(cx);

    ui.horizontal(|ui| {
        caption(ui, &t, "Looks");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let save = ui.add(Button::new(&t, "Save current").flat());
            if save.clicked() && state.saving.is_none() {
                state.saving = Some(String::new());
                state.focus = true;
            }
        });
    });
    ui.add_space(t.spacing.grid);

    let mut focus = std::mem::take(&mut state.focus);
    if let Some(draft) = state.saving.as_mut() {
        let mut done = None;
        ui.horizontal(|ui| {
            let entry = ui.add(
                Entry::new(&t, draft, "Look name")
                    .hint(free_name(&looks))
                    .width(150.0),
            );
            if std::mem::take(&mut focus) {
                entry.request_focus();
            }
            let enter = entry.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let escape = ui.input(|i| i.key_pressed(Key::Escape));
            if ui.add(Button::new(&t, "Save Look").accent()).clicked() || enter {
                done = Some(true);
            } else if ui.add(Button::new(&t, "Cancel")).clicked() || escape {
                done = Some(false);
            }
        });
        match done {
            Some(true) => {
                // An empty name takes the hint, the first free "Look N".
                let name = match draft.trim() {
                    "" => free_name(&looks),
                    typed => typed.to_owned(),
                };
                state.saving = None;
                save(cx, &mut state, &name, false);
            }
            Some(false) => state.saving = None,
            None => {}
        }
        ui.add_space(t.spacing.grid);
    }

    if looks.is_empty() {
        note(
            ui,
            &t,
            "No Looks yet. Save the frame to reuse it on other screenshots.",
        );
    } else {
        let mut apply = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0 * t.spacing.grid, 2.0 * t.spacing.grid);
            for look in &looks {
                let selected = current.as_ref() == Some(&look.frame);
                let is_default = look.name.eq_ignore_ascii_case(&default);
                let response = card(ui, &t, look, selected, is_default);
                if response.clicked() {
                    apply = Some(look.name.clone());
                }
                context(&t, &response, |menu| {
                    if menu.item("Apply", None).clicked() {
                        apply = Some(look.name.clone());
                    }
                    let mut on = is_default;
                    if menu
                        .check("Use for new screenshots", &mut on, None)
                        .clicked()
                    {
                        set_default(cx, if on { &look.name } else { "" });
                    }
                    menu.separator();
                    if menu.item("Delete…", None).clicked() {
                        state.deleting = Some(look.name.clone());
                    }
                });
            }
        });
        if let Some(name) = apply {
            let _ = cx.run("snap.look.apply", json!({ "name": name }));
        }
    }
    ui.add_space(2.0 * t.spacing.grid);
    default_row(ui, cx, &looks, &default);
    ui.add_space(3.0 * t.spacing.grid);

    dialogs(ui, cx, &mut state);
    ui.data_mut(|d| d.insert_temp(state_id(), state));
}

/// Sets the Look new screenshots start with (empty for none).
pub fn set_default(cx: &mut Cx, name: &str) {
    let _ = cx.run(
        "settings.set",
        json!({ "key": DEFAULT_LOOK, "value": name }),
    );
}

/// Saves the document's frame as `name`; a Look of that name opens the replace dialog.
fn save(cx: &mut Cx, state: &mut LooksState, name: &str, confirm: bool) {
    let mut params = json!({ "name": name });
    if confirm {
        params["confirm"] = json!(true);
    }
    match cx.run_asking("snap.look.save", params) {
        // The new card in the list is the feedback.
        Run::Done(_) => {}
        Run::Failed(e) if e.code == ErrorCode::NeedsConfirm => {
            state.replacing = Some(name.to_owned());
        }
        _ => {}
    }
}

/// The "New screenshots" row: which Look a capture, paste or open starts with.
fn default_row(ui: &mut Ui, cx: &mut Cx, looks: &[Look], default: &str) {
    let t = cx.tokens;
    let mut options: Vec<&str> = vec!["None"];
    options.extend(looks.iter().map(|l| l.name.as_str()));
    let before = looks
        .iter()
        .position(|l| l.name.eq_ignore_ascii_case(default))
        .map_or(0, |i| i + 1);
    let mut index = before;
    let mut row = None;
    Card::new(&t).show(ui, |card| {
        row = Some(card.row(Row::new("New screenshots")).rect);
    });
    let Some(row) = row else {
        return;
    };
    let pad = 1.5 * t.spacing.grid;
    let changed = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(row.shrink2(Vec2::new(pad, 0.0)))
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.add(Dropdown::new(&t, "Default Look", &mut index, &options))
                    .changed()
            },
        )
        .inner;
    if changed && index != before {
        let name = index
            .checked_sub(1)
            .and_then(|i| looks.get(i))
            .map_or("", |l| l.name.as_str());
        set_default(cx, name);
    }
}

/// One Look card: the miniature, its name under it, the accent ring when it is the document's
/// frame and a dot when new screenshots use it.
fn card(ui: &mut Ui, t: &Tokens, look: &Look, selected: bool, is_default: bool) -> Response {
    let c = &t.colors;
    let height = TILE.y + t.spacing.grid + t.type_scale.caption + 2.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(TILE.x, height), Sense::click());
    let mut access = format!("Look: {}", look.name);
    if is_default {
        access.push_str(", default");
    }
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &access));
    let tile = Rect::from_min_size(rect.min, TILE);
    let radius = CornerRadius::same(t.radii.button);
    paint_miniature(ui, t, tile, &look.frame);
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(tile, radius, c.fg.gamma_multiply(0.08));
    }
    if selected {
        painter.rect_stroke(
            tile,
            radius,
            Stroke::new(2.0, c.accent_bg),
            StrokeKind::Inside,
        );
    }
    if is_default {
        let at = Pos2::new(tile.max.x - 7.0, tile.min.y + 7.0);
        painter.circle_filled(at, 4.0, c.accent_bg);
        painter.circle_stroke(at, 4.0, Stroke::new(1.0, c.card_bg));
    }
    name_text(
        ui,
        t,
        Pos2::new(tile.center().x, tile.max.y + t.spacing.grid),
        TILE.x,
        &look.name,
        selected,
    );
    // A long name is cut under the card; the tooltip has all of it.
    response.on_hover_text(&look.name)
}

/// The replace and delete dialogs, while open.
fn dialogs(ui: &mut Ui, cx: &mut Cx, state: &mut LooksState) {
    let t = cx.tokens;
    if let Some(name) = state.replacing.clone() {
        let dialog = AlertDialog::new("anchan-look-replace", format!("Replace “{name}”?"))
            .body("A Look with this name exists. Looks have no undo, so its settings are lost.")
            .response("cancel", "Cancel", Appearance::Default)
            .response("replace", "Replace", Appearance::Destructive)
            .default_response("cancel")
            .close_response("cancel");
        if let Some(choice) = dialog.show(&t, ui.ctx()) {
            state.replacing = None;
            if choice == "replace" {
                save(cx, state, &name, true);
            }
        }
    }
    if let Some(name) = state.deleting.clone() {
        let dialog = AlertDialog::new("anchan-look-delete", format!("Delete “{name}”?"))
            .body("The Look is removed for good. Screenshots that use it keep their frame.")
            .response("cancel", "Cancel", Appearance::Default)
            .response("delete", "Delete", Appearance::Destructive)
            .default_response("cancel")
            .close_response("cancel");
        if let Some(choice) = dialog.show(&t, ui.ctx()) {
            state.deleting = None;
            if choice == "delete"
                && let Run::Done(_) =
                    cx.run("snap.look.delete", json!({ "name": name, "confirm": true }))
            {
                cx.toast(format!("Deleted Look “{name}”"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_looks_take_the_first_free_name() {
        let look = |name: &str| Look {
            name: name.into(),
            frame: Value::Null,
        };
        assert_eq!(free_name(&[]), "Look 1");
        assert_eq!(free_name(&[look("look 2")]), "Look 3");
        assert_eq!(free_name(&[look("Sunset"), look("LOOK 3")]), "Look 4");
    }
}
