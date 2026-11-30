//! The mini picker's Palettes tab.
//!
//! - Search filters `palette.list { query }`; "+" creates a palette (`palette.create`) named
//!   "Palette N", the first free number.
//! - The active palette comes first, expanded as a grid of its colors and an add cell
//!   (`palette.color.add` with the current color). The others are collapsed cards with a color
//!   strip; clicking a card's header expands or collapses it.
//! - A click on a color runs `pick.set`; right-click opens the swatch menu. Rename… shows an
//!   entry over the palette's grid: Enter runs `palette.color.rename`, Esc drops it.
//! - Import and Export ask for a file with `app.choose_file`, then run `palette.import` or
//!   `palette.export` (of the active palette) with the chosen path. The chooser asks before
//!   replacing a file, so the export is sent confirmed.

use egui::{
    Align, Align2, CornerRadius, FontId, Key, Layout, Pos2, Rect, Role, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
};
use serde_json::{Value, json};
use shade_ui_kit::fonts;
use shade_ui_kit::widgets::swatch::{RING_OUTSET, Swatch};
use shade_ui_kit::widgets::{Button, Entry, Icon, menu as kit_menu};

use super::adjust::palette_colors;
use super::{MiniState, Rename, SwatchTarget, menu, paint_search, run};
use crate::dispatch::{Cx, Run};
use crate::pick::stage::text_of;

/// The accessible name of the search entry.
pub const SEARCH_NAME: &str = "Search palettes and colors";
/// The accessible name of the new-palette button.
pub const NEW_NAME: &str = "New palette";
/// The accessible name of the rename entry.
pub const RENAME_NAME: &str = "Color name";
/// The button labels at the bottom.
pub const IMPORT: &str = "Import";
pub const EXPORT: &str = "Export";
/// Size of a grid color.
const GRID_SWATCH: f32 = 30.0;
/// Height of a card's header.
const HEADER: f32 = 40.0;
/// Size of one strip cell of a collapsed card.
const STRIP_CELL: Vec2 = Vec2::new(18.0, 12.0);
/// The palette formats Import reads.
const IMPORT_PATTERNS: &[&str] = &["*.gpl", "*.ase", "*.json", "*.hex", "*.txt"];

/// One palette as `palette.list` gives it.
struct PaletteRow {
    name: String,
    active: bool,
    count: usize,
    colors: Vec<String>,
}

/// Draws the Palettes tab.
pub fn show(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState) {
    let t = cx.tokens;
    search_row(ui, cx, state);
    ui.add_space(t.spacing.panel);

    let list = super::palette_list(cx, &state.search);
    let mut palettes: Vec<PaletteRow> = list
        .get("palettes")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|p| {
                    Some(PaletteRow {
                        name: text_of(p, "name")?.to_string(),
                        active: p.get("active").and_then(Value::as_bool).unwrap_or(false),
                        count: p
                            .get("count")
                            .and_then(Value::as_u64)
                            .and_then(|n| usize::try_from(n).ok())
                            .unwrap_or(0),
                        colors: p
                            .get("colors")
                            .and_then(Value::as_array)
                            .map(|c| {
                                c.iter()
                                    .filter_map(Value::as_str)
                                    .map(str::to_owned)
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    // The active palette first, the rest in library order.
    palettes.sort_by_key(|p| !p.active);

    let footer = t.spacing.control + t.spacing.panel + 1.0;
    let height = (ui.available_height() - footer).max(0.0);
    ScrollArea::vertical()
        .id_salt("shade-mini-palettes")
        .max_height(height)
        .min_scrolled_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if palettes.is_empty() {
                let text = if state.search.trim().is_empty() {
                    "No palettes yet. Make one with +, or import one."
                } else {
                    "No palette or color matches."
                };
                ui.label(
                    egui::RichText::new(text)
                        .size(t.type_scale.caption)
                        .color(t.colors.fg_dim),
                );
            }
            for p in &palettes {
                card(ui, cx, state, p);
                ui.add_space(t.spacing.grid * 2.0);
            }
        });
    // The search may hide the active palette; Export still exports it.
    let active = super::active_name(&super::palette_list(cx, ""));
    footer_row(ui, cx, state, active.as_deref());
}

/// The search entry and the new-palette button.
fn search_row(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState) {
    let t = cx.tokens;
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), t.spacing.control),
        Layout::right_to_left(Align::Center),
        |ui| {
            if ui.add(Button::icon(&t, Icon::Plus, NEW_NAME)).clicked() {
                new_palette(cx);
            }
            let width = ui.available_width();
            let response = ui
                .push_id("shade-mini-search", |ui| {
                    ui.add(
                        Entry::new(&t, &mut state.search, SEARCH_NAME)
                            .hint(format!("      {SEARCH_NAME}"))
                            .width(width),
                    )
                })
                .inner;
            let at = Pos2::new(response.rect.min.x + 14.0, response.rect.center().y);
            paint_search(ui, at, t.colors.fg_dim);
        },
    );
}

/// Creates "Palette N" with the first free N.
fn new_palette(cx: &mut Cx) {
    let list = super::palette_list(cx, "");
    let taken: Vec<String> = list
        .get("palettes")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|p| text_of(p, "name"))
                .map(str::to_lowercase)
                .collect()
        })
        .unwrap_or_default();
    let name = (1..)
        .map(|n| format!("Palette {n}"))
        .find(|n| !taken.contains(&n.to_lowercase()))
        .unwrap_or_else(|| "Palette".into());
    let _ = cx.run("palette.create", json!({ "name": name }));
}

/// One palette's card.
fn card(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState, p: &PaletteRow) {
    let t = cx.tokens;
    let toggled = state
        .toggled
        .iter()
        .any(|n| n.eq_ignore_ascii_case(&p.name));
    let renaming = state
        .rename
        .as_ref()
        .is_some_and(|r| r.target.palette.eq_ignore_ascii_case(&p.name));
    let expanded = p.active != toggled || renaming;
    let pad = t.spacing.panel;
    let width = ui.available_width();
    let top = ui.cursor().min;

    // The header: chevron, name, the active dot and the count.
    let header = Rect::from_min_size(top, Vec2::new(width, HEADER));
    let body_h = if expanded {
        grid_height(width - 2.0 * pad, p.count + 1)
    } else {
        STRIP_CELL.y + pad - 4.0
    };
    let rename_h = if renaming {
        t.spacing.control + t.spacing.grid
    } else {
        0.0
    };
    let card = Rect::from_min_size(top, Vec2::new(width, HEADER + rename_h + body_h));
    ui.painter()
        .rect_filled(card, CornerRadius::same(t.radii.card), t.colors.card_bg);
    let response = ui.interact(
        header,
        ui.scope_id().with(("shade-mini-card", &p.name)),
        Sense::click(),
    );
    if response.hovered() {
        ui.painter().rect_filled(
            header,
            CornerRadius::same(t.radii.card),
            t.colors.fg.gamma_multiply(0.04),
        );
    }
    let chevron = Rect::from_center_size(
        Pos2::new(header.min.x + pad + 6.0, header.center().y),
        Vec2::splat(16.0),
    );
    let icon = if expanded {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    icon.paint(ui.painter(), chevron, t.colors.fg);
    let name_at = Pos2::new(chevron.max.x + t.spacing.grid * 2.0, header.center().y);
    let font = if p.active {
        FontId::new(t.type_scale.body, fonts::bold())
    } else {
        FontId::proportional(t.type_scale.body)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(p.name.clone(), font, t.colors.fg);
    let name_w = galley.size().x;
    ui.painter().galley(
        Pos2::new(name_at.x, name_at.y - galley.size().y / 2.0),
        galley,
        t.colors.fg,
    );
    if p.active {
        ui.painter().circle_filled(
            Pos2::new(name_at.x + name_w + 8.0, name_at.y),
            3.0,
            t.colors.accent_fg,
        );
    }
    ui.painter().text(
        Pos2::new(header.max.x - pad, header.center().y),
        Align2::RIGHT_CENTER,
        p.count.to_string(),
        FontId::proportional(t.type_scale.caption),
        t.colors.fg_dim,
    );
    let label = if p.active {
        format!("{} (active)", p.name)
    } else {
        p.name.clone()
    };
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, expanded, &label));
    if response.clicked() {
        if toggled {
            state.toggled.retain(|n| !n.eq_ignore_ascii_case(&p.name));
        } else {
            state.toggled.push(p.name.clone());
        }
    }

    let body = Rect::from_min_max(
        Pos2::new(card.min.x + pad, header.max.y),
        Pos2::new(card.max.x - pad, card.max.y),
    );
    let mut inner = ui.new_child(
        UiBuilder::new()
            .max_rect(body)
            .layout(Layout::top_down(Align::Min)),
    );
    if expanded {
        if rename_h > 0.0 {
            rename_row(&mut inner, cx, state);
        }
        grid(&mut inner, cx, state, &p.name);
    } else {
        strip(
            &inner,
            cx,
            Pos2::new(name_at.x, header.max.y - 4.0 + STRIP_CELL.y),
            &p.colors,
            body.width(),
        );
    }
    ui.allocate_rect(card, Sense::hover());
}

/// The height of a grid of `cells` in `width`.
fn grid_height(width: f32, cells: usize) -> f32 {
    let cell = GRID_SWATCH + 2.0 * RING_OUTSET;
    let columns = ((width / cell).floor() as usize).max(1);
    cells.div_ceil(columns) as f32 * cell + 8.0
}

/// A collapsed card's strip: one small cell per color.
fn strip(ui: &Ui, cx: &Cx, at: Pos2, colors: &[String], width: f32) {
    let t = cx.tokens;
    let room = ((width - (at.x - ui.max_rect().min.x)) / STRIP_CELL.x)
        .floor()
        .max(0.0) as usize;
    let shown: Vec<_> = colors
        .iter()
        .take(room)
        .filter_map(|h| crate::app::hex_color(h))
        .collect();
    if shown.is_empty() {
        return;
    }
    let rect = Rect::from_min_size(
        at - Vec2::new(0.0, STRIP_CELL.y),
        Vec2::new(STRIP_CELL.x * shown.len() as f32, STRIP_CELL.y),
    );
    let painter = ui.painter();
    for (i, c) in shown.iter().enumerate() {
        let cell = Rect::from_min_size(
            rect.min + Vec2::new(STRIP_CELL.x * i as f32, 0.0),
            STRIP_CELL,
        );
        let radius = match (i == 0, i + 1 == shown.len()) {
            (true, true) => CornerRadius::same(3),
            (true, false) => CornerRadius {
                nw: 3,
                sw: 3,
                ne: 0,
                se: 0,
            },
            (false, true) => CornerRadius {
                nw: 0,
                sw: 0,
                ne: 3,
                se: 3,
            },
            _ => CornerRadius::ZERO,
        };
        painter.rect_filled(cell, radius, *c);
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, t.colors.border),
        StrokeKind::Inside,
    );
}

/// An expanded palette's colors and its add cell.
fn grid(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState, name: &str) {
    let t = cx.tokens;
    let palette = cx
        .query("palette.get", json!({ "name": name }))
        .unwrap_or_default();
    let colors = palette_colors(&palette);
    let current = cx
        .query("pick.get", json!({}))
        .ok()
        .and_then(|v| text_of(&v, "hex").map(str::to_owned))
        .unwrap_or_default();
    let cell = GRID_SWATCH + 2.0 * RING_OUTSET;
    let columns = ((ui.available_width() / cell).floor() as usize).max(1);
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let mut index = 0;
    let total = colors.len() + 1;
    while index < total {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for _ in 0..columns {
                if index >= total {
                    break;
                }
                if let Some((color, hex, cname)) = colors.get(index) {
                    let out = ui
                        .push_id(("shade-mini-grid", name, index), |ui| {
                            Swatch::new(&t, *color)
                                .name(cname.as_deref())
                                .size(GRID_SWATCH)
                                .selected(*hex == current)
                                .show(ui)
                        })
                        .inner;
                    if out.response.clicked() {
                        let _ = cx.run("pick.set", json!({ "value": hex }));
                    }
                    let target = SwatchTarget {
                        palette: name.to_string(),
                        index,
                        hex: hex.clone(),
                    };
                    let _ = kit_menu::context(&t, &out.response, |m| {
                        menu::swatch(m, cx, state, &target)
                    });
                } else {
                    add_cell(ui, cx, name, &current);
                }
                index += 1;
            }
        });
    }
}

/// The dashed "+" cell that adds the current color to `palette`.
fn add_cell(ui: &mut Ui, cx: &mut Cx, palette: &str, current: &str) {
    let t = cx.tokens;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::splat(GRID_SWATCH + 2.0 * RING_OUTSET), Sense::click());
    let body = rect.shrink(RING_OUTSET);
    let color = if response.hovered() {
        t.colors.fg
    } else {
        t.colors.fg_dim
    };
    let dash = Stroke::new(1.2, color.gamma_multiply(0.7));
    let pts = [
        body.left_top(),
        body.right_top(),
        body.right_bottom(),
        body.left_bottom(),
        body.left_top(),
    ];
    for pair in pts.windows(2) {
        ui.painter().extend(egui::Shape::dashed_line(
            &[pair[0], pair[1]],
            dash,
            3.0,
            3.0,
        ));
    }
    Icon::Plus.paint(ui.painter(), body, color);
    let name = format!("Add color to {palette}");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    if response.clicked() {
        let _ = cx.run(
            "palette.color.add",
            json!({ "palette": palette, "color": current }),
        );
    }
}

/// The rename entry over a palette's grid.
fn rename_row(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState) {
    let t = cx.tokens;
    let Some(Rename { target, mut text }) = state.rename.clone() else {
        return;
    };
    let response = ui
        .push_id("shade-mini-rename", |ui| {
            ui.add(Entry::new(&t, &mut text, RENAME_NAME).width(ui.available_width()))
        })
        .inner;
    ui.add_space(t.spacing.grid);
    if !response.has_focus() && !response.lost_focus() {
        response.request_focus();
    }
    if response.lost_focus() {
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        state.rename = None;
        if enter && !text.trim().is_empty() {
            let _ = cx.run(
                "palette.color.rename",
                json!({ "palette": target.palette, "index": target.index, "name": text.trim() }),
            );
        }
    } else if ui.input(|i| i.key_pressed(Key::Escape)) {
        state.rename = None;
    } else {
        state.rename = Some(Rename { target, text });
    }
}

/// Import and Export.
fn footer_row(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState, active: Option<&str>) {
    let t = cx.tokens;
    ui.add_space(t.spacing.panel);
    let gap = t.spacing.panel;
    let half = ((ui.available_width() - gap) / 2.0).max(0.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let busy = state.import.is_some() || state.export.is_some();
        if ui
            .add_enabled(!busy, Button::new(&t, IMPORT).min_width(half))
            .clicked()
        {
            let params = json!({
                "mode": "open",
                "title": "Import palette",
                "filters": [{ "name": "Palettes", "patterns": IMPORT_PATTERNS }],
            });
            match cx.run("app.choose_file", params) {
                Run::Started(ticket) => state.import = Some(ticket),
                Run::Done(v) => import(cx, &v),
                Run::Failed(_) => {}
            }
        }
        let can_export = active.is_some() && !busy;
        if ui
            .add_enabled(can_export, Button::new(&t, EXPORT).min_width(half))
            .clicked()
            && let Some(name) = active
        {
            let params = json!({
                "mode": "save",
                "title": "Export palette",
                "suggested_name": format!("{name}.gpl"),
            });
            match cx.run("app.choose_file", params) {
                Run::Started(ticket) => state.export = Some((ticket, name.to_string())),
                Run::Done(v) => export(cx, &v, name),
                Run::Failed(_) => {}
            }
        }
    });
}

/// Finishes an import or export once its file chooser answered. Called every frame.
pub(crate) fn collect_files(cx: &mut Cx, state: &mut MiniState) {
    if let Some(ticket) = state.import
        && let Some(result) = cx.finished(ticket)
    {
        state.import = None;
        if let Ok(v) = result {
            import(cx, &v);
        }
    }
    if let Some((ticket, name)) = state.export.clone()
        && let Some(result) = cx.finished(ticket)
    {
        state.export = None;
        if let Ok(v) = result {
            export(cx, &v, &name);
        }
    }
}

fn import(cx: &mut Cx, chosen: &Value) {
    if let Some(path) = text_of(chosen, "path")
        && let Some(done) = run(cx, "palette.import", json!({ "path": path }))
    {
        let name = text_of(&done, "name").unwrap_or("palette").to_string();
        cx.toast(format!("Imported {name}"));
    }
}

fn export(cx: &mut Cx, chosen: &Value, name: &str) {
    if let Some(path) = text_of(chosen, "path") {
        let params = json!({ "name": name, "path": path, "confirm": true });
        if run(cx, "palette.export", params).is_some() {
            cx.toast(format!("Exported {name}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_height_counts_rows() {
        let cell = GRID_SWATCH + 2.0 * RING_OUTSET;
        assert_eq!(grid_height(cell * 8.0, 8), cell + 8.0);
        assert_eq!(grid_height(cell * 8.0, 9), 2.0 * cell + 8.0);
        assert_eq!(grid_height(1.0, 2), 2.0 * cell + 8.0);
    }
}
