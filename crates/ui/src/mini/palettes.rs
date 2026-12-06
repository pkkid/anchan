//! The mini picker's Palettes tab.
//!
//! - Search filters `palette.list { query }`; "+" creates a palette (`palette.create`) named
//!   "Palette N", the first free number.
//! - The palettes come in library order: "Recent colors" first (it fills itself with the
//!   eyedropper's picks, newest first), then the others. Recent colors and the active palette
//!   start expanded, as a grid of their colors; the others start collapsed to a color strip.
//!   Clicking a card's header (a collapsed card anywhere) expands or collapses it.
//! - A palette's header: double-click its name, or right-click it for Rename…, to rename it in
//!   place (`palette.rename`, Enter keeps it, Esc drops it). The same menu has Set as Active
//!   Palette and Delete Palette (`palette.delete`, with Undo in the toast). Dragging a header
//!   moves the palette (`palette.move`); Recent colors stays first and does not move.
//! - A click on a color runs `pick.set` and selects it; Delete (or Backspace) removes the
//!   selected color (`palette.color.remove`). Dragging a color moves it: to another place in its
//!   palette, or into another one (`palette.color.move`), before the color it is dropped on,
//!   or at the end on the add cell or a collapsed card. A color dragged out of Recent colors is
//!   copied (`palette.color.add` at that place), and nothing drops into Recent colors. Right-click opens the swatch menu. Rename… shows
//!   an entry over the palette's grid: Enter runs `palette.color.rename`, Esc drops it. Recent
//!   colors has no add cell, and its swatch menu only uses, copies out or removes a color.
//! - Import and Export ask for a file with `app.choose_file`, then run `palette.import` or
//!   `palette.export` (of the active palette) with the chosen path. The chooser asks before
//!   replacing a file, so the export is sent confirmed.

use anchan_ui_kit::fonts;
use anchan_ui_kit::widgets::swatch::{RING_OUTSET, Swatch};
use anchan_ui_kit::widgets::{Button, Entry, Icon, Menu, menu as kit_menu};
use egui::{
    Align, Align2, CornerRadius, FontId, Key, Layout, Modifiers, Pos2, Rect, Role, ScrollArea,
    Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
};
use serde_json::{Value, json};

use super::{MiniState, Rename, SwatchTarget, menu, paint_search};
use crate::dispatch::{Cx, Run};
use crate::palette_tray::{self, PaletteColor, Summary};
use crate::pick::stage::text_of;

/// The accessible name of the search entry.
pub const SEARCH_NAME: &str = "Search palettes and colors";
/// The accessible name of the new-palette button.
pub const NEW_NAME: &str = "New palette";
/// The accessible name of the rename entry.
pub const RENAME_NAME: &str = "Color name";
/// The accessible name of the palette rename entry.
pub const PALETTE_NAME_ENTRY: &str = "Palette name";
/// The button labels at the bottom.
pub const IMPORT: &str = "Import";
pub const EXPORT: &str = "Export";
/// The palette header menu's labels.
pub const RENAME_PALETTE: &str = "Rename…";
pub const SET_ACTIVE: &str = "Set as Active Palette";
pub const DELETE_PALETTE: &str = "Delete Palette";
/// What an empty "Recent colors" says.
pub const RECENT_EMPTY: &str = "Colors you pick show up here.";
/// Size of a grid color.
const GRID_SWATCH: f32 = 30.0;
/// Height of a card's header.
const HEADER: f32 = 40.0;
/// Size of one strip cell of a collapsed card.
const STRIP_CELL: Vec2 = Vec2::new(18.0, 12.0);
/// The palette formats Import reads.
const IMPORT_PATTERNS: &[&str] = &["*.gpl", "*.ase", "*.json", "*.hex", "*.txt"];

/// Draws the Palettes tab.
pub fn show(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState) {
    let t = cx.tokens;
    delete_selected(ui, cx, state);
    search_row(ui, cx, state);
    ui.add_space(t.spacing.panel);

    // Library order: "Recent colors" first, then the palettes as the person ordered them.
    let palettes = palette_tray::list(cx, Some(&state.search));
    // Reordering needs every palette on screen.
    let can_drag = state.search.trim().is_empty();

    // Room below Import and Export too, as at the top of the tab.
    let footer = t.spacing.control + 2.0 * t.spacing.panel + 1.0;
    let height = (ui.available_height() - footer).max(0.0);
    ScrollArea::vertical()
        .id_salt("anchan-mini-palettes")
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
            let mut cards = Vec::with_capacity(palettes.len());
            let mut zones = Vec::new();
            for p in &palettes {
                cards.push(card(ui, cx, state, p, can_drag, &mut zones));
                ui.add_space(t.spacing.grid * 2.0);
            }
            drop_palette(ui, cx, state, &palettes, &cards);
            drop_color(ui, cx, state, &zones);
        });
    // The search may hide the active palette; Export still exports it.
    let active = palette_tray::active(cx).map(|p| p.name);
    footer_row(ui, cx, state, active.as_deref());
}

/// Delete or Backspace removes the selected color, unless a text field has the keys. A
/// selection the palette no longer has (removed, moved, renamed away) is dropped first.
pub(crate) fn delete_selected(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState) {
    let Some(sel) = state.selected.clone() else {
        return;
    };
    let still = palette_tray::get(cx, &sel.palette)
        .and_then(|p| p.colors.get(sel.index).map(|c| c.hex == sel.hex))
        .unwrap_or(false);
    if !still {
        state.selected = None;
        return;
    }
    if ui.ctx().text_edit_focused() {
        return;
    }
    let delete = ui.input_mut(|i| {
        i.consume_key(Modifiers::NONE, Key::Delete) | i.consume_key(Modifiers::NONE, Key::Backspace)
    });
    if delete {
        state.selected = None;
        let _ = cx.run(
            "palette.color.remove",
            json!({ "palette": sel.palette, "index": sel.index }),
        );
    }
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
                .push_id("anchan-mini-search", |ui| {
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
    let taken: Vec<String> = palette_tray::list(cx, None)
        .into_iter()
        .map(|p| p.name.to_lowercase())
        .collect();
    let name = (1..)
        .map(|n| format!("Palette {n}"))
        .find(|n| !taken.contains(&n.to_lowercase()))
        .unwrap_or_else(|| "Palette".into());
    let _ = cx.run("palette.create", json!({ "name": name }));
}

/// One palette's card: its rect and its header's place in the drag.
struct Card {
    rect: Rect,
    /// Recent colors: it never moves.
    fixed: bool,
}

/// Where a dragged color can land: before the color at `index` of `palette` (`index` equal
/// to its length is the end).
pub(crate) struct Zone {
    pub rect: Rect,
    pub palette: String,
    pub index: usize,
    /// Recent colors takes no colors.
    pub recent: bool,
    /// A whole collapsed card (its end), not one cell of a grid.
    pub card: bool,
}

/// Whether a card starts expanded: "Recent colors" and the active palette.
fn starts_expanded(p: &Summary) -> bool {
    p.active || p.auto
}

/// One palette's card.
fn card(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut MiniState,
    p: &Summary,
    can_drag: bool,
    zones: &mut Vec<Zone>,
) -> Card {
    let t = cx.tokens;
    let toggled = state
        .toggled
        .iter()
        .any(|n| n.eq_ignore_ascii_case(&p.name));
    let renaming = state
        .rename
        .as_ref()
        .is_some_and(|r| r.target.palette.eq_ignore_ascii_case(&p.name));
    let expanded = starts_expanded(p) != toggled || renaming;
    let pad = t.spacing.panel;
    let width = ui.available_width();
    let top = ui.cursor().min;

    // The header: chevron, name, the active dot and the count.
    let header = Rect::from_min_size(top, Vec2::new(width, HEADER));
    let body_h = if !expanded {
        STRIP_CELL.y + pad - 4.0
    } else if p.auto && p.count == 0 {
        t.type_scale.caption + pad
    } else {
        grid_height(width - 2.0 * pad, p.count + usize::from(!p.auto))
    };
    let rename_h = if renaming {
        t.spacing.control + t.spacing.grid
    } else {
        0.0
    };
    let card = Rect::from_min_size(top, Vec2::new(width, HEADER + rename_h + body_h));
    let radius = CornerRadius::same(t.radii.card);
    ui.painter().rect_filled(card, radius, t.colors.card_bg);
    // A collapsed card is one target, so its hover covers the whole card; an expanded one is
    // only its header, rounded at the top.
    let (target, hover_radius) = if expanded {
        let r = t.radii.card;
        (
            header,
            CornerRadius {
                nw: r,
                ne: r,
                sw: 0,
                se: 0,
            },
        )
    } else {
        (card, radius)
    };
    let draggable = can_drag && !p.auto;
    let sense = if draggable {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let response = ui.interact(
        target,
        ui.scope_id().with(("anchan-mini-card", &p.name)),
        sense,
    );
    let dragging = state
        .drag
        .as_ref()
        .is_some_and(|n| n.eq_ignore_ascii_case(&p.name));
    if dragging {
        ui.painter().rect_stroke(
            card,
            radius,
            Stroke::new(1.5, t.colors.accent_fg.gamma_multiply(0.6)),
            StrokeKind::Inside,
        );
    } else if response.hovered() && state.drag.is_none() {
        ui.painter()
            .rect_filled(target, hover_radius, t.colors.fg.gamma_multiply(0.04));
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
    let count_w = 32.0;
    let editing_name = state
        .palette_rename
        .as_ref()
        .is_some_and(|(from, _)| from.eq_ignore_ascii_case(&p.name));
    if editing_name {
        let field = Rect::from_min_max(
            Pos2::new(name_at.x, header.center().y - t.spacing.control / 2.0),
            Pos2::new(
                header.max.x - pad - count_w,
                header.center().y + t.spacing.control / 2.0,
            ),
        );
        let mut field_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(field)
                .layout(Layout::left_to_right(Align::Center)),
        );
        palette_name_entry(&mut field_ui, cx, state);
    } else {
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
    if response.drag_started() && draggable {
        state.drag = Some(p.name.clone());
    }
    if response.double_clicked() && !p.auto {
        state.palette_rename = Some((p.name.clone(), p.name.clone()));
    } else if response.clicked() {
        if toggled {
            state.toggled.retain(|n| !n.eq_ignore_ascii_case(&p.name));
        } else {
            state.toggled.push(p.name.clone());
        }
    }
    if !p.auto {
        let _ = kit_menu::context(&t, &response, |m| header_menu(m, cx, state, p));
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
        if p.auto && p.count == 0 {
            inner.label(
                egui::RichText::new(RECENT_EMPTY)
                    .size(t.type_scale.caption)
                    .color(t.colors.fg_dim),
            );
        } else {
            grid(&mut inner, cx, state, &p.name, p.auto, zones);
        }
    } else {
        // A collapsed card takes a dropped color at its end.
        zones.push(Zone {
            rect: card,
            palette: p.name.clone(),
            index: p.count,
            recent: p.auto,
            card: true,
        });
        strip(
            &inner,
            Pos2::new(name_at.x, header.max.y - 4.0 + STRIP_CELL.y),
            &p.colors,
            body.width(),
        );
    }
    ui.allocate_rect(card, Sense::hover());
    Card {
        rect: card,
        fixed: p.auto,
    }
}

/// A palette header's menu: Rename…, Set as Active Palette and Delete Palette.
fn header_menu(m: &mut Menu<'_, '_>, cx: &mut Cx, state: &mut MiniState, p: &Summary) {
    if m.item(RENAME_PALETTE, None).clicked() {
        state.palette_rename = Some((p.name.clone(), p.name.clone()));
    }
    if !p.active && m.item(SET_ACTIVE, None).clicked() {
        let _ = cx.run("palette.activate", json!({ "name": p.name }));
    }
    m.separator();
    if m.item(DELETE_PALETTE, None).clicked() {
        let done = cx.run("palette.delete", json!({ "name": p.name, "confirm": true }));
        if matches!(done, Run::Done(_)) {
            cx.toast_undo(format!("Deleted {}", p.name), "palette.undo");
        }
    }
}

/// The entry that renames a palette in its header: Enter runs `palette.rename`, Esc or
/// leaving the field drops it.
fn palette_name_entry(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState) {
    let t = cx.tokens;
    let Some((from, mut text)) = state.palette_rename.clone() else {
        return;
    };
    let response = ui
        .push_id("anchan-mini-palette-rename", |ui| {
            ui.add(Entry::new(&t, &mut text, PALETTE_NAME_ENTRY).width(ui.available_width()))
        })
        .inner;
    if !response.has_focus() && !response.lost_focus() {
        response.request_focus();
    }
    if response.lost_focus() {
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        state.palette_rename = None;
        let to = text.trim();
        if enter && !to.is_empty() && to != from {
            let _ = cx.run("palette.rename", json!({ "name": from, "to": to }));
            // Keep the card as it was: its expanded state is kept by name.
            for n in &mut state.toggled {
                if n.eq_ignore_ascii_case(&from) {
                    *n = to.to_owned();
                }
            }
        }
    } else if ui.input(|i| i.key_pressed(Key::Escape)) {
        state.palette_rename = None;
    } else {
        state.palette_rename = Some((from, text));
    }
}

/// While a palette card is dragged: a line where it would land, and on release the move
/// (`palette.move`). Recent colors stays first, so nothing lands above it.
fn drop_palette(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut MiniState,
    palettes: &[Summary],
    cards: &[Card],
) {
    let Some(name) = state.drag.clone() else {
        return;
    };
    let Some(from) = palettes
        .iter()
        .position(|p| p.name.eq_ignore_ascii_case(&name))
    else {
        state.drag = None;
        return;
    };
    let t = cx.tokens;
    let first = cards.iter().take_while(|c| c.fixed).count();
    let pointer = ui.ctx().pointer_interact_pos();
    // The slot before card `k`; the slot after the last card is `cards.len()`.
    let slot = pointer.map_or(from, |at| {
        cards
            .iter()
            .position(|c| at.y < c.rect.center().y)
            .unwrap_or(cards.len())
            .max(first)
    });
    let line_y = match cards.get(slot) {
        Some(c) => c.rect.min.y - t.spacing.grid,
        None => cards.last().map_or(0.0, |c| c.rect.max.y + t.spacing.grid),
    };
    if let Some(c) = cards.first() {
        ui.painter().hline(
            c.rect.x_range(),
            line_y,
            Stroke::new(2.0, t.colors.accent_fg),
        );
    }
    if ui.input(|i| i.pointer.any_released()) {
        state.drag = None;
        let to = if slot > from { slot - 1 } else { slot };
        if to != from {
            let _ = cx.run("palette.move", json!({ "name": name, "to_index": to }));
        }
    } else {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
}

/// While a color is dragged: the color under the pointer, a bar where it would land, and on
/// release the move or, out of Recent colors, the copy.
pub(crate) fn drop_color(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState, zones: &[Zone]) {
    let Some(from) = state.color_drag.clone() else {
        return;
    };
    let t = cx.tokens;
    let pointer = ui.ctx().pointer_interact_pos();
    let zone = pointer.and_then(|at| zones.iter().find(|z| z.rect.contains(at) && !z.recent));
    // Above the swatches, whose own drop ring would otherwise cover the mark.
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::unique("anchan-mini-color-drag"),
    ));
    if let Some(z) = zone {
        if z.card {
            painter.rect_stroke(
                z.rect,
                CornerRadius::same(t.radii.card),
                Stroke::new(2.0, t.colors.accent_fg),
                StrokeKind::Inside,
            );
        } else {
            // A bar in the gap before the color it lands in front of.
            let bar = Rect::from_center_size(
                Pos2::new(z.rect.min.x, z.rect.center().y),
                Vec2::new(3.0, z.rect.height() - 2.0 * RING_OUTSET + 4.0),
            );
            painter.rect_filled(bar, CornerRadius::same(2), t.colors.accent_fg);
        }
    }
    if let (Some(at), Some(color)) = (pointer, crate::app::hex_color(&from.hex)) {
        let ghost = Rect::from_center_size(at + Vec2::new(14.0, 14.0), Vec2::splat(20.0));
        painter.rect_filled(ghost, CornerRadius::same(5), color);
        painter.rect_stroke(
            ghost,
            CornerRadius::same(5),
            Stroke::new(1.0, t.colors.border),
            StrokeKind::Inside,
        );
    }
    if !ui.input(|i| i.pointer.any_released()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        return;
    }
    state.color_drag = None;
    let Some(z) = zone else {
        return;
    };
    state.selected = None;
    if from.recent {
        let _ = cx.run(
            "palette.color.add",
            json!({ "palette": z.palette, "color": from.hex, "index": z.index }),
        );
    } else if z.palette.eq_ignore_ascii_case(&from.palette) {
        let to = if z.index > from.index {
            z.index - 1
        } else {
            z.index
        };
        if to != from.index {
            let _ = cx.run(
                "palette.color.move",
                json!({ "palette": from.palette, "index": from.index, "to_index": to }),
            );
        }
    } else {
        let _ = cx.run(
            "palette.color.move",
            json!({
                "palette": from.palette,
                "index": from.index,
                "to_palette": z.palette,
                "to_index": z.index,
            }),
        );
    }
}

/// The height of a grid of `cells` in `width`.
fn grid_height(width: f32, cells: usize) -> f32 {
    let cell = GRID_SWATCH + 2.0 * RING_OUTSET;
    let columns = ((width / cell).floor() as usize).max(1);
    cells.div_ceil(columns) as f32 * cell + 8.0
}

/// A collapsed card's strip: one small cell per color, every cell the same whole number of
/// pixels on whole pixels, rounded only at the strip's ends. No outline: drawn inside the
/// strip, it narrowed the end cells and made the cells look different sizes.
fn strip(ui: &Ui, at: Pos2, colors: &[String], width: f32) {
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
    let ppp = ui.ctx().pixels_per_point();
    let snap = |v: f32| (v * ppp).round() / ppp;
    let cell_w = snap(STRIP_CELL.x).max(1.0 / ppp);
    let origin = Pos2::new(snap(at.x), snap(at.y - STRIP_CELL.y));
    let height = snap(STRIP_CELL.y);
    let painter = ui.painter();
    let last = shown.len() - 1;
    for (i, c) in shown.iter().enumerate() {
        let cell = Rect::from_min_size(
            origin + Vec2::new(cell_w * i as f32, 0.0),
            Vec2::new(cell_w, height),
        );
        let (left, right) = (i == 0, i == last);
        let radius = CornerRadius {
            nw: if left { 3 } else { 0 },
            sw: if left { 3 } else { 0 },
            ne: if right { 3 } else { 0 },
            se: if right { 3 } else { 0 },
        };
        painter.rect_filled(cell, radius, *c);
    }
}

/// An expanded palette's colors and its add cell (none for "Recent colors", `recent`).
fn grid(
    ui: &mut Ui,
    cx: &mut Cx,
    state: &mut MiniState,
    name: &str,
    recent: bool,
    zones: &mut Vec<Zone>,
) {
    let t = cx.tokens;
    let colors = palette_tray::get(cx, name)
        .map(|p| p.colors)
        .unwrap_or_default();
    let current = palette_tray::current_hex(cx).unwrap_or_default();
    let cell = GRID_SWATCH + 2.0 * RING_OUTSET;
    let columns = ((ui.available_width() / cell).floor() as usize).max(1);
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let mut index = 0;
    let total = colors.len() + usize::from(!recent);
    while index < total {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            for _ in 0..columns {
                if index >= total {
                    break;
                }
                if let Some(PaletteColor {
                    color,
                    hex,
                    name: cname,
                }) = colors.get(index)
                {
                    let target = SwatchTarget {
                        palette: name.to_string(),
                        index,
                        hex: hex.clone(),
                        recent,
                    };
                    // The selected color, or with none selected, the current color.
                    let selected = match &state.selected {
                        Some(sel) => *sel == target,
                        None => *hex == current,
                    };
                    let out = ui
                        .push_id(("anchan-mini-grid", name, index), |ui| {
                            Swatch::new(&t, *color)
                                .name(Some(cname))
                                .size(GRID_SWATCH)
                                .selected(selected)
                                // Drops land in gaps (`drop_color`), not on a color.
                                .no_drop()
                                .show(ui)
                        })
                        .inner;
                    if out.response.clicked() {
                        let _ = cx.run("pick.set", json!({ "value": hex }));
                        state.selected = Some(target.clone());
                    }
                    if out.response.drag_started() {
                        state.color_drag = Some(target.clone());
                    }
                    zones.push(Zone {
                        rect: out.response.rect,
                        palette: name.to_string(),
                        index,
                        recent,
                        card: false,
                    });
                    let _ = kit_menu::context(&t, &out.response, |m| {
                        menu::swatch(m, cx, state, &target)
                    });
                } else {
                    let rect = add_cell(ui, cx, name, &current);
                    zones.push(Zone {
                        rect,
                        palette: name.to_string(),
                        index,
                        recent,
                        card: false,
                    });
                }
                index += 1;
            }
        });
    }
}

/// The "+" cell that adds the current color to `palette`: a faint tile shaped like a swatch.
fn add_cell(ui: &mut Ui, cx: &mut Cx, palette: &str, current: &str) -> Rect {
    let t = cx.tokens;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::splat(GRID_SWATCH + 2.0 * RING_OUTSET), Sense::click());
    let body = rect.shrink(RING_OUTSET);
    // A faint tile the shape of the swatches beside it (a thin dashed outline does not draw
    // cleanly this small), brighter under the pointer.
    // The "+" stays solid; only the tile brightens under the pointer.
    let color = t.colors.fg;
    let fill = if response.hovered() {
        t.colors.fg.gamma_multiply(0.12)
    } else {
        t.colors.fg.gamma_multiply(0.05)
    };
    let radius = t.radii.swatch(body.width()).round().clamp(0.0, 255.0) as u8;
    ui.painter()
        .rect_filled(body, CornerRadius::same(radius), fill);
    Icon::Plus.paint(ui.painter(), body, color);
    let name = format!("Add color to {palette}");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
    if response.clicked() {
        let _ = cx.run(
            "palette.color.add",
            json!({ "palette": palette, "color": current }),
        );
    }
    rect
}

/// The rename entry over a palette's grid.
fn rename_row(ui: &mut Ui, cx: &mut Cx, state: &mut MiniState) {
    let t = cx.tokens;
    let Some(Rename { target, mut text }) = state.rename.clone() else {
        return;
    };
    let response = ui
        .push_id("anchan-mini-rename", |ui| {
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
        && let Some(done) = cx.run("palette.import", json!({ "path": path })).ok()
    {
        let name = text_of(&done, "name").unwrap_or("palette").to_string();
        cx.toast(format!("Imported {name}"));
    }
}

fn export(cx: &mut Cx, chosen: &Value, name: &str) {
    if let Some(path) = text_of(chosen, "path") {
        let params = json!({ "name": name, "path": path, "confirm": true });
        if cx.run("palette.export", params).ok().is_some() {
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
