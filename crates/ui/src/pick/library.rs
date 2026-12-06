//! The palettes library (docs/ux-guidelines.md §7 Pick): the palette list column, then the
//! active palette as a grid of named color cards ending in an "Add current" card. It takes the
//! stage while the rail's Palettes button is active, and keys resolve in the `palettes`
//! context then, so Ctrl+Z runs `palette.undo` (the Pick screen sets the context).
//!
//! - The list: search (`palette.list` with `query`), a row per palette (click runs
//!   `palette.activate`, right-click renames or deletes), New (`palette.create`, then rename)
//!   and Import (`app.choose_file`, then `palette.import`).
//! - The grid: a click loads the color (`pick.set`), a drag onto another card or onto a
//!   palette in the list runs `palette.color.move`, right-click removes it
//!   (`palette.color.remove`). "Add current" runs `palette.color.add`.
//! - Export runs `app.choose_file`, then `palette.export`; a file that exists asks first.
//! - Delete asks first. Adds and deletes show a toast whose Undo runs `palette.undo`.
//!
//! The view state (search, rename draft, open dialogs, file choosers in flight) lives in egui
//! memory; everything else is read from the session each frame.

use anchan_core::ErrorCode;
use anchan_ui_kit::fonts;
use anchan_ui_kit::widgets::checker::color32;
use anchan_ui_kit::widgets::menu::{context, popover};
use anchan_ui_kit::widgets::{AlertDialog, Appearance, Button, Entry, Icon};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Rect, Response, RichText, Role,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2,
};
use serde_json::{Value, json};

use crate::dispatch::{Cx, Run, Ticket};
use crate::palette_tray::{PaletteColor, PaletteData, Summary, add_color, current_hex, get, list};
use crate::pick::stage::text_of;

/// Room kept on the left for the floating rail.
const RAIL_CLEARANCE: f32 = 56.0;
/// Width of the palette list column.
const LIST_WIDTH: f32 = 240.0;
/// Height of a palette row in the list.
const ROW_HEIGHT: f32 = 64.0;
/// Side of a color chip in a palette row.
const CHIP: f32 = 14.0;
/// The most chips a palette row shows.
const CHIPS: usize = 8;
/// The narrowest a color card gets.
const CARD_MIN_WIDTH: f32 = 116.0;
/// Height of a color card, and of its color part.
const CARD_HEIGHT: f32 = 132.0;
const CARD_COLOR_HEIGHT: f32 = 82.0;
/// The base name of a new palette.
const NEW_NAME: &str = "New palette";
/// The file types Import offers.
const IMPORT_PATTERNS: &[&str] = &["*.gpl", "*.ase", "*.json", "*.hex", "*.txt"];

/// A color card being dragged.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CardDrag {
    palette: String,
    index: usize,
}

/// The palette name being renamed and the draft.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Rename {
    from: String,
    draft: String,
    /// Focus the entry on its first frame.
    focus: bool,
}

/// The library's view state.
#[derive(Debug, Clone, Default)]
struct LibraryState {
    search: String,
    renaming: Option<Rename>,
    /// The palette the delete dialog asks about.
    deleting: Option<String>,
    /// The file chooser of Import, while it runs.
    importing: Option<Ticket>,
    /// The palette being exported and its file chooser, while it runs.
    exporting: Option<(String, Ticket)>,
    /// The palette and path the overwrite dialog asks about.
    overwrite: Option<(String, String)>,
}

/// Draws the palettes library in the stage.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    let id = Id::unique("anchan-palettes-library");
    let mut state: LibraryState = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    poll(cx, &mut state);

    let t = cx.tokens;
    let area = ui.max_rect();
    let area = Rect::from_min_max(area.min + Vec2::new(RAIL_CLEARANCE, 0.0), area.max);
    let list_rect = Rect::from_min_size(area.min, Vec2::new(LIST_WIDTH, area.height()));
    let main_rect = Rect::from_min_max(
        pos2(list_rect.max.x + t.spacing.panel, area.min.y),
        area.max,
    );

    let palettes = list(cx, None);
    let active = palettes.iter().find(|p| p.active).cloned();
    ui.scope_builder(UiBuilder::new().max_rect(list_rect), |ui| {
        sidebar(ui, cx, &mut state, &palettes);
    });
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(main_rect)
            .layout(Layout::top_down(Align::Min)),
        |ui| match active.and_then(|a| get(cx, &a.name)) {
            Some(data) => palette_view(ui, cx, &mut state, &data),
            None => empty(ui, cx, &mut state),
        },
    );
    dialogs(ui, cx, &mut state);
    ui.data_mut(|d| d.insert_temp(id, state));
}

/// Collects the file choosers of Import and Export once they answered.
fn poll(cx: &mut Cx, state: &mut LibraryState) {
    if let Some(ticket) = state.importing
        && let Some(result) = cx.finished(ticket)
    {
        state.importing = None;
        if let Some(path) = chosen_path(&result) {
            import(cx, &path);
        }
    }
    if let Some((name, ticket)) = state.exporting.clone()
        && let Some(result) = cx.finished(ticket)
    {
        state.exporting = None;
        if let Some(path) = chosen_path(&result) {
            export(cx, state, &name, &path, false);
        }
    }
}

/// The path an `app.choose_file` result names.
fn chosen_path(result: &Result<Value, anchan_engine::CmdError>) -> Option<String> {
    result
        .as_ref()
        .ok()
        .and_then(|v| text_of(v, "path"))
        .map(str::to_owned)
}

/// Imports the palette file at `path` and makes it the active palette.
fn import(cx: &mut Cx, path: &str) {
    if let Run::Done(p) = cx.run("palette.import", json!({ "path": path }))
        && let Some(name) = text_of(&p, "name")
    {
        let name = name.to_string();
        let _ = cx.run("palette.activate", json!({ "name": name }));
        cx.toast(format!("Imported {name}"));
    }
}

/// Exports `name` to `path`; a file that exists opens the overwrite dialog unless `confirm`.
fn export(cx: &mut Cx, state: &mut LibraryState, name: &str, path: &str, confirm: bool) {
    let mut params = json!({ "name": name, "path": path });
    if confirm {
        params["confirm"] = json!(true);
    }
    match cx.run_asking("palette.export", params) {
        Run::Done(_) => cx.toast(format!("Exported {name}")),
        Run::Failed(e) if e.code == ErrorCode::NeedsConfirm => {
            state.overwrite = Some((name.to_string(), path.to_string()));
        }
        _ => {}
    }
}

/// The `app.choose_file` params of Import.
pub fn import_dialog() -> Value {
    json!({
        "mode": "open",
        "title": "Import palette",
        "filters": [{ "name": "Palettes", "patterns": IMPORT_PATTERNS }],
    })
}

/// The `app.choose_file` params of Export for the palette `name`.
pub fn export_dialog(name: &str) -> Value {
    let base: String = name
        .chars()
        .map(|c| if matches!(c, '/' | '\\') { '-' } else { c })
        .take(200)
        .collect();
    json!({
        "mode": "save",
        "title": "Export palette",
        "suggested_name": format!("{base}.gpl"),
        "filters": [
            { "name": "GIMP palette", "patterns": ["*.gpl"] },
            { "name": "Adobe swatch exchange", "patterns": ["*.ase"] },
            { "name": "JSON", "patterns": ["*.json"] },
            { "name": "CSS variables", "patterns": ["*.css"] },
            { "name": "SCSS variables", "patterns": ["*.scss"] },
            { "name": "Hex list", "patterns": ["*.hex", "*.txt"] },
        ],
    })
}

/// The first free "New palette" name, ignoring case.
fn free_name(palettes: &[Summary]) -> String {
    let taken = |n: &str| palettes.iter().any(|p| p.name.eq_ignore_ascii_case(n));
    (1..)
        .map(|k| match k {
            1 => NEW_NAME.to_string(),
            k => format!("{NEW_NAME} {k}"),
        })
        .find(|n| !taken(n))
        .unwrap_or_else(|| NEW_NAME.to_string())
}

/// The palette list column: search, the rows, then New and Import.
fn sidebar(ui: &mut Ui, cx: &mut Cx, state: &mut LibraryState, all: &[Summary]) {
    let t = cx.tokens;
    let g = t.spacing.grid;
    let rect = ui.max_rect();
    ui.painter()
        .rect_filled(rect, CornerRadius::same(t.radii.card), t.colors.card_bg);
    let inner = rect.shrink(1.5 * g);
    let buttons_height = t.spacing.control;
    let top = Rect::from_min_max(
        inner.min,
        pos2(inner.max.x, inner.max.y - buttons_height - g),
    );
    let bottom = Rect::from_min_max(pos2(inner.min.x, inner.max.y - buttons_height), inner.max);

    ui.scope_builder(
        UiBuilder::new()
            .max_rect(top)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.add(Entry::new(&t, &mut state.search, "Search palettes").hint("Search palettes"));
            ui.add_space(g);
            let shown = if state.search.trim().is_empty() {
                all.to_vec()
            } else {
                list(cx, Some(&state.search))
            };
            ScrollArea::vertical()
                .id_salt("anchan-palettes-list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.5 * g;
                    for p in &shown {
                        palette_row(ui, cx, state, p);
                    }
                });
        },
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(bottom)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            let half = (bottom.width() - g) / 2.0;
            if ui
                .add(Button::new(&t, "New").with_icon(Icon::Plus).min_width(half))
                .clicked()
            {
                new_palette(cx, state, all);
            }
            if ui.add(Button::new(&t, "Import").min_width(half)).clicked()
                && state.importing.is_none()
            {
                match cx.run("app.choose_file", import_dialog()) {
                    Run::Started(ticket) => state.importing = Some(ticket),
                    Run::Done(v) => {
                        if let Some(path) = chosen_path(&Ok(v)) {
                            import(cx, &path);
                        }
                    }
                    Run::Failed(_) => {}
                }
            }
        },
    );
}

/// Creates the next free "New palette", makes it active and starts renaming it.
fn new_palette(cx: &mut Cx, state: &mut LibraryState, all: &[Summary]) {
    let name = free_name(all);
    if let Run::Done(_) = cx.run("palette.create", json!({ "name": name })) {
        let _ = cx.run("palette.activate", json!({ "name": name }));
        state.search.clear();
        state.renaming = Some(Rename {
            from: name.clone(),
            draft: name,
            focus: true,
        });
    }
}

/// One palette in the list: its name, count and first colors. A card dropped on it moves
/// there.
fn palette_row(ui: &mut Ui, cx: &mut Cx, state: &mut LibraryState, p: &Summary) {
    let t = cx.tokens;
    let g = t.spacing.grid;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click());
    let label = format!("Palette {}", p.name);
    let active = p.active;
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, active, &label));

    let dragging = response.dnd_hover_payload::<CardDrag>();
    let radius = CornerRadius::same(t.radii.button);
    let fill = if p.active {
        t.colors.accent_bg.gamma_multiply(0.25)
    } else if response.hovered() || dragging.is_some() {
        t.colors.fg.gamma_multiply(0.07)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, radius, fill);
    if dragging
        .as_ref()
        .is_some_and(|d| !d.palette.eq_ignore_ascii_case(&p.name))
    {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, t.colors.accent_fg),
            StrokeKind::Inside,
        );
    }
    let text_pos = rect.min + Vec2::new(1.5 * g, 1.5 * g);
    painter.text(
        text_pos,
        Align2::LEFT_TOP,
        &p.name,
        FontId::new(t.type_scale.body, fonts::bold()),
        t.colors.fg,
    );
    painter.text(
        pos2(rect.max.x - 1.5 * g, text_pos.y),
        Align2::RIGHT_TOP,
        p.count.to_string(),
        FontId::proportional(t.type_scale.caption),
        t.colors.fg_dim,
    );
    if let Some(data) = get(cx, &p.name) {
        let painter = ui.painter();
        let y = rect.max.y - 1.5 * g - CHIP;
        for (i, c) in data.colors.iter().take(CHIPS).enumerate() {
            let chip = Rect::from_min_size(
                pos2(text_pos.x + i as f32 * (CHIP + 4.0), y),
                Vec2::splat(CHIP),
            );
            painter.rect_filled(chip, CornerRadius::same(3), color32(c.color));
        }
    }

    if response.clicked() && !p.active {
        let _ = cx.run("palette.activate", json!({ "name": p.name }));
    }
    if let Some(drag) = response.dnd_release_payload::<CardDrag>()
        && !drag.palette.eq_ignore_ascii_case(&p.name)
    {
        let _ = cx.run(
            "palette.color.move",
            json!({ "palette": drag.palette, "index": drag.index, "to_palette": p.name }),
        );
    }
    if !p.auto {
        context(&t, &response, |menu| {
            if menu.item("Rename…", None).clicked() {
                // The name is edited in the header, which shows the active palette.
                if !p.active {
                    let _ = cx.run("palette.activate", json!({ "name": p.name }));
                }
                start_rename(state, &p.name);
            }
            if menu.item("Delete…", None).clicked() {
                state.deleting = Some(p.name.clone());
            }
        });
    }
}

fn start_rename(state: &mut LibraryState, name: &str) {
    state.renaming = Some(Rename {
        from: name.to_string(),
        draft: name.to_string(),
        focus: true,
    });
}

/// No palette yet: a caption and a New button.
fn empty(ui: &mut Ui, cx: &mut Cx, state: &mut LibraryState) {
    let t = cx.tokens;
    ui.add_space(4.0 * t.spacing.panel);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new("No palettes yet")
                .size(t.type_scale.title)
                .color(t.colors.fg),
        );
        ui.label(RichText::new("Create one, or import a palette file.").color(t.colors.fg_dim));
        ui.add_space(t.spacing.panel);
        if ui.add(Button::new(&t, "New palette").accent()).clicked() {
            new_palette(cx, state, &[]);
        }
    });
}

/// The active palette: its header and the grid of color cards.
fn palette_view(ui: &mut Ui, cx: &mut Cx, state: &mut LibraryState, data: &PaletteData) {
    header(ui, cx, state, data);
    ui.add_space(cx.tokens.spacing.panel);
    let current = current_hex(cx);
    ScrollArea::vertical()
        .id_salt("anchan-palette-grid")
        .auto_shrink([false, false])
        .show(ui, |ui| grid(ui, cx, data, current.as_deref()));
}

/// The palette name (an entry while renaming), its count, and Export and the palette menu.
fn header(ui: &mut Ui, cx: &mut Cx, state: &mut LibraryState, data: &PaletteData) {
    let t = cx.tokens;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            let renaming = state
                .renaming
                .as_ref()
                .is_some_and(|r| r.from.eq_ignore_ascii_case(&data.name));
            if renaming {
                rename_entry(ui, cx, state);
            } else {
                ui.label(
                    RichText::new(&data.name)
                        .font(FontId::new(t.type_scale.title_large, fonts::bold()))
                        .color(t.colors.fg),
                );
            }
            let n = data.colors.len();
            let count = if n == 1 {
                "1 color".to_string()
            } else {
                format!("{n} colors")
            };
            ui.label(RichText::new(count).color(t.colors.fg_dim));
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let menu = ui.add(Button::icon(&t, Icon::Menu, "Palette menu"));
            if !data.auto {
                popover(&t, &menu, |m| {
                    if m.item("Rename…", None).clicked() {
                        start_rename(state, &data.name);
                    }
                    if m.item("Delete…", None).clicked() {
                        state.deleting = Some(data.name.clone());
                    }
                });
            }
            if ui.add(Button::new(&t, "Export")).clicked() && state.exporting.is_none() {
                match cx.run("app.choose_file", export_dialog(&data.name)) {
                    Run::Started(ticket) => state.exporting = Some((data.name.clone(), ticket)),
                    Run::Done(v) => {
                        if let Some(path) = chosen_path(&Ok(v)) {
                            export(cx, state, &data.name, &path, false);
                        }
                    }
                    Run::Failed(_) => {}
                }
            }
        });
    });
}

/// The rename entry: Enter or leaving it renames, Esc keeps the name.
fn rename_entry(ui: &mut Ui, cx: &mut Cx, state: &mut LibraryState) {
    let t = cx.tokens;
    let Some(rename) = state.renaming.as_mut() else {
        return;
    };
    let response = ui.add(Entry::new(&t, &mut rename.draft, "Palette name").width(320.0));
    if rename.focus {
        response.request_focus();
        rename.focus = false;
    }
    if !response.lost_focus() {
        return;
    }
    let cancel = ui.input(|i| i.key_pressed(Key::Escape));
    let Some(rename) = state.renaming.take() else {
        return;
    };
    let to = rename.draft.trim();
    if !cancel && !to.is_empty() && to != rename.from {
        let _ = cx.run("palette.rename", json!({ "name": rename.from, "to": to }));
    }
}

/// The color cards in as many columns as fit, then "Add current".
fn grid(ui: &mut Ui, cx: &mut Cx, data: &PaletteData, current: Option<&str>) {
    let t = cx.tokens;
    let gap = 2.0 * t.spacing.grid;
    let width = ui.available_width();
    let columns = (((width + gap) / (CARD_MIN_WIDTH + gap)).floor() as usize).max(1);
    let card_width = (width - gap * (columns - 1) as f32) / columns as f32;
    let cells = data.colors.len() + usize::from(!data.auto);
    let rows = cells.div_ceil(columns);
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(width, rows as f32 * (CARD_HEIGHT + gap)),
        Sense::hover(),
    );
    let cell = |i: usize| {
        let (row, col) = (i / columns, i % columns);
        Rect::from_min_size(
            area.min
                + Vec2::new(
                    col as f32 * (card_width + gap),
                    row as f32 * (CARD_HEIGHT + gap),
                ),
            Vec2::new(card_width, CARD_HEIGHT),
        )
    };
    for (i, color) in data.colors.iter().enumerate() {
        let selected = current == Some(color.hex.as_str());
        card(ui, cx, data, i, color, cell(i), selected);
    }
    if !data.auto {
        add_card(ui, cx, &data.name, cell(data.colors.len()));
    }
}

/// One color card: the color on top, the name and hex below.
fn card(
    ui: &mut Ui,
    cx: &mut Cx,
    data: &PaletteData,
    index: usize,
    color: &PaletteColor,
    rect: Rect,
    selected: bool,
) {
    let t = cx.tokens;
    let g = t.spacing.grid;
    let id = ui.scope_id().with(("anchan-palette-card", index));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let label = format!("Color {} {}", color.name, color.hex);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &label));
    let response = response.on_hover_text(format!("{}\n{}", color.name, color.hex));
    response.dnd_set_drag_payload(CardDrag {
        palette: data.name.clone(),
        index,
    });
    let hovering = response
        .dnd_hover_payload::<CardDrag>()
        .is_some_and(|d| d.index != index || !d.palette.eq_ignore_ascii_case(&data.name));

    let radius = CornerRadius::same(t.radii.card);
    let painter = ui.painter();
    painter.add(t.shadows.small.as_shape(rect, radius));
    painter.rect_filled(rect, radius, t.colors.card_bg);
    let top = Rect::from_min_size(rect.min, Vec2::new(rect.width(), CARD_COLOR_HEIGHT));
    let top_radius = CornerRadius {
        nw: t.radii.card,
        ne: t.radii.card,
        sw: 0,
        se: 0,
    };
    painter.rect_filled(top, top_radius, color32(color.color));
    let text_x = rect.min.x + 1.5 * g;
    painter.text(
        pos2(text_x, top.max.y + 1.5 * g),
        Align2::LEFT_TOP,
        &color.name,
        FontId::new(t.type_scale.body, fonts::bold()),
        t.colors.fg,
    );
    painter.text(
        pos2(text_x, rect.max.y - 1.5 * g),
        Align2::LEFT_BOTTOM,
        &color.hex,
        FontId::monospace(t.type_scale.caption),
        t.colors.fg_dim,
    );
    let ring = if hovering || response.has_focus() {
        Some(t.colors.accent_fg)
    } else if selected {
        Some(t.colors.fg)
    } else {
        None
    };
    if let Some(ring) = ring {
        painter.rect_stroke(rect, radius, Stroke::new(2.0, ring), StrokeKind::Inside);
    }

    if response.clicked() {
        let _ = cx.run("pick.set", json!({ "value": color.hex }));
    }
    if let Some(drag) = response.dnd_release_payload::<CardDrag>() {
        let same = drag.palette.eq_ignore_ascii_case(&data.name);
        if same && drag.index != index {
            let _ = cx.run(
                "palette.color.move",
                json!({ "palette": data.name, "index": drag.index, "to_index": index }),
            );
        } else if !same {
            let _ = cx.run(
                "palette.color.move",
                json!({
                    "palette": drag.palette,
                    "index": drag.index,
                    "to_palette": data.name,
                }),
            );
        }
    }
    context(&t, &response, |menu| {
        if menu.item("Remove", None).clicked() {
            remove_color(cx, &data.name, index, &color.name);
        }
    });
}

/// Removes a color and shows a toast with Undo.
fn remove_color(cx: &mut Cx, palette: &str, index: usize, name: &str) {
    if let Run::Done(_) = cx.run(
        "palette.color.remove",
        json!({ "palette": palette, "index": index }),
    ) {
        cx.toast_undo(format!("Removed {name}"), "palette.undo");
    }
}

/// The dashed "Add current" card: adds the current Pick color to the palette.
fn add_card(ui: &mut Ui, cx: &mut Cx, palette: &str, rect: Rect) {
    let t = cx.tokens;
    let id = ui.scope_id().with("anchan-palette-add-current");
    let response: Response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add current"));
    let color = if response.hovered() {
        t.colors.fg
    } else {
        t.colors.fg_dim
    };
    let painter = ui.painter();
    let r = rect.shrink(1.0);
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    painter.extend(Shape::dashed_line(
        &corners,
        Stroke::new(1.5, t.colors.border.gamma_multiply(2.0)),
        6.0,
        4.0,
    ));
    let plus = Rect::from_center_size(rect.center() - Vec2::new(0.0, 12.0), Vec2::splat(20.0));
    Icon::Plus.paint(painter, plus, color);
    painter.text(
        rect.center() + Vec2::new(0.0, 16.0),
        Align2::CENTER_CENTER,
        "Add current",
        FontId::proportional(t.type_scale.body),
        color,
    );
    if response.clicked()
        && let Some(hex) = current_hex(cx)
    {
        add_color(cx, Some(palette), &hex);
    }
}

/// The delete and overwrite dialogs, while open.
fn dialogs(ui: &mut Ui, cx: &mut Cx, state: &mut LibraryState) {
    let t = cx.tokens;
    if let Some(name) = state.deleting.clone() {
        let dialog = AlertDialog::new("anchan-palette-delete", format!("Delete {name}?"))
            .body("The palette and its colors are removed. Undo brings them back.")
            .response("cancel", "Cancel", Appearance::Default)
            .response("delete", "Delete", Appearance::Destructive)
            .default_response("cancel")
            .close_response("cancel");
        if let Some(choice) = dialog.show(&t, ui.ctx()) {
            state.deleting = None;
            if choice == "delete"
                && let Run::Done(_) =
                    cx.run("palette.delete", json!({ "name": name, "confirm": true }))
            {
                cx.toast_undo(format!("Deleted {name}"), "palette.undo");
            }
        }
    }
    if let Some((name, path)) = state.overwrite.clone() {
        let file = std::path::Path::new(&path)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        let dialog = AlertDialog::new("anchan-palette-overwrite", format!("Replace {file}?"))
            .body("A file with this name already exists. Replacing it overwrites its contents.")
            .response("cancel", "Cancel", Appearance::Default)
            .response("replace", "Replace", Appearance::Destructive)
            .default_response("cancel")
            .close_response("cancel");
        if let Some(choice) = dialog.show(&t, ui.ctx()) {
            state.overwrite = None;
            if choice == "replace" {
                export(cx, state, &name, &path, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(name: &str) -> Summary {
        Summary {
            name: name.into(),
            count: 0,
            active: false,
            auto: false,
            colors: Vec::new(),
        }
    }

    #[test]
    fn new_palettes_take_the_first_free_name() {
        assert_eq!(free_name(&[]), "New palette");
        assert_eq!(
            free_name(&[summary("new PALETTE"), summary("New palette 3")]),
            "New palette 2"
        );
    }

    #[test]
    fn export_suggests_a_plain_file_name() {
        let d = export_dialog("a/b\\c");
        assert_eq!(d["suggested_name"], "a-b-c.gpl");
        assert_eq!(d["mode"], "save");
    }
}
