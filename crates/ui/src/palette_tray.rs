//! The palette tray (docs/ux-guidelines.md §2): the 64 px strip under the stage, the same in
//! Snap and Pick. It holds the active palette dropdown (`palette.activate`), its swatches and
//! the recent colors from "Recent colors"; in the narrow layout (`compact`), the active palette
//! only.
//!
//! A swatch click loads the color with `pick.set` in Pick, and in Snap recolors the selection
//! or sets the tool color ([`crate::snap::style::recolor`]). "+" adds the current Pick color to
//! the active palette (`palette.color.add`), with a toast whose Undo runs `palette.undo`. A
//! color dropped on the strip is added the same way.
//!
//! The read helpers here ([`list`], [`active`], [`get`], [`current_hex`]) and [`add_color`]
//! are shared with the palettes library, the mini picker, the loupe and the ruler settings.

use anchan_core::Color;
use anchan_engine::Tool;
use anchan_ui_kit::widgets::swatch::{RING_OUTSET, Swatch, SwatchItem, SwatchShape, SwatchStrip};
use anchan_ui_kit::widgets::{Button, Dropdown, Icon};
use egui::{Align, Layout, Rect, RichText, ScrollArea, Stroke, Ui, UiBuilder, Vec2, pos2};
use serde_json::{Value, json};

use crate::dispatch::{Cx, Run};
use crate::pick::stage::{color_of, text_of};

/// Side of a palette swatch in the tray.
const SWATCH: f32 = 26.0;
/// Diameter of a recent color.
const RECENT: f32 = 22.0;
/// How many recent picks the tray shows, newest first.
const RECENT_KEPT: usize = 6;
/// Room for the separator and the "Recent" caption, with their gaps.
const RECENT_LABEL_WIDTH: f32 = 80.0;

/// One palette in `palette.list`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Summary {
    pub name: String,
    pub count: usize,
    pub active: bool,
    /// The automatic "Recent colors" palette.
    pub auto: bool,
    /// Its colors' hex values.
    pub colors: Vec<String>,
}

/// A color of a palette, from `palette.get`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PaletteColor {
    pub name: String,
    pub hex: String,
    pub color: Color,
}

/// A palette with its colors, from `palette.get`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PaletteData {
    pub name: String,
    pub auto: bool,
    pub colors: Vec<PaletteColor>,
}

/// The palettes `palette.list` keeps for `query` (all of them without one), in order.
pub(crate) fn list(cx: &mut Cx, query: Option<&str>) -> Vec<Summary> {
    let params = match query.map(str::trim).filter(|q| !q.is_empty()) {
        Some(q) => json!({ "query": q }),
        None => json!({}),
    };
    let Ok(listing) = cx.query("palette.list", params) else {
        return Vec::new();
    };
    listing
        .get("palettes")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|p| {
                    Some(Summary {
                        name: text_of(p, "name")?.to_string(),
                        count: p.get("count").and_then(Value::as_u64).unwrap_or(0) as usize,
                        active: p.get("active").and_then(Value::as_bool).unwrap_or(false),
                        auto: p.get("auto").is_some_and(|a| !a.is_null()),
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
        .unwrap_or_default()
}

/// The active palette, if there is one.
pub(crate) fn active(cx: &mut Cx) -> Option<Summary> {
    list(cx, None).into_iter().find(|p| p.active)
}

/// The palette named `name`, with its colors.
pub(crate) fn get(cx: &mut Cx, name: &str) -> Option<PaletteData> {
    let p = cx.query("palette.get", json!({ "name": name })).ok()?;
    let colors = p
        .get("colors")
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|c| {
                    let value = c.get("color")?;
                    Some(PaletteColor {
                        name: text_of(c, "name").unwrap_or_default().to_string(),
                        hex: text_of(value, "hex")?.to_string(),
                        color: color_of(value)?,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(PaletteData {
        name: text_of(&p, "name")?.to_string(),
        auto: p.get("auto").is_some_and(|a| !a.is_null()),
        colors,
    })
}

/// The current Pick color's hex.
pub(crate) fn current_hex(cx: &mut Cx) -> Option<String> {
    let state = cx.query("pick.get", json!({})).ok()?;
    text_of(&state, "hex").map(str::to_owned)
}

/// Adds `color` (any text the parser reads) to `palette`, the active one when `None`, and
/// shows a toast with Undo. Without any palette, it creates "My colors" holding the color.
pub(crate) fn add_color(cx: &mut Cx, palette: Option<&str>, color: &str) {
    let has_palette = palette.is_some() || list(cx, None).iter().any(|p| p.active);
    if !has_palette {
        let created = cx.run(
            "palette.create",
            json!({ "name": "My colors", "colors": [color] }),
        );
        if let Run::Done(_) = created {
            cx.toast_undo("Created My colors", "palette.undo");
        }
        return;
    }
    let mut params = json!({ "color": color });
    if let Some(name) = palette {
        params["palette"] = json!(name);
    }
    if let Run::Done(v) = cx.run("palette.color.add", params) {
        let into = v
            .get("palette")
            .and_then(|p| text_of(p, "name"))
            .unwrap_or("the palette")
            .to_string();
        let index = v.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let named = v
            .get("palette")
            .and_then(|p| p.get("colors"))
            .and_then(Value::as_array)
            .and_then(|c| c.get(index))
            .and_then(|c| text_of(c, "name"))
            .unwrap_or(color)
            .to_string();
        cx.toast_undo(format!("Added {named} to {into}"), "palette.undo");
    }
}

/// What clicking a color does: recolor in Snap, load it everywhere else.
fn apply(cx: &mut Cx, tool: Tool, color: &PaletteColor) {
    if tool == Tool::Snap {
        crate::snap::style::recolor(cx, color.color);
    } else {
        let _ = cx.run("pick.set", json!({ "value": color.hex }));
    }
}

/// Draws the tray content in `tool`'s screen. `compact` is the narrow layout.
pub fn show(ui: &mut Ui, cx: &mut Cx, compact: bool, tool: Tool) {
    let t = cx.tokens;
    ui.spacing_mut().item_spacing.x = 2.0 * t.spacing.grid;
    let palettes = list(cx, None);
    let active = palettes.iter().find(|p| p.active).map(|p| p.name.clone());

    if palettes.is_empty() {
        ui.label(RichText::new("No palettes").color(t.colors.fg_dim));
    } else {
        let names: Vec<&str> = palettes.iter().map(|p| p.name.as_str()).collect();
        let mut selected = palettes.iter().position(|p| p.active).unwrap_or(0);
        let chosen = selected;
        if ui
            .add(Dropdown::new(&t, "Active palette", &mut selected, &names))
            .changed()
            && selected != chosen
            && let Some(name) = names.get(selected)
        {
            let _ = cx.run("palette.activate", json!({ "name": name }));
        }
    }
    if compact {
        return;
    }

    // "+" sits at the end; the swatches take the rest, clipped before it.
    let full = ui.max_rect();
    let start = ui.cursor().min.x;
    let mut end = full.max.x;
    if tool == Tool::Pick {
        let side = t.spacing.control;
        let rect = Rect::from_center_size(
            pos2(full.max.x - side / 2.0, full.center().y),
            Vec2::splat(side),
        );
        end = rect.min.x - 2.0 * t.spacing.grid;
        let plus = ui.put(rect, Button::icon(&t, Icon::Plus, "Add current color"));
        if plus.clicked()
            && let Some(hex) = current_hex(cx)
        {
            add_color(cx, None, &hex);
        }
    }
    let strip = Rect::from_min_max(pos2(start, full.min.y), pos2(end, full.max.y));
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(strip)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.set_clip_rect(strip.intersect(ui.clip_rect()));
            swatches(ui, cx, tool, &palettes, active.as_deref());
        },
    );
}

/// The active palette's swatches, then the recent picks.
fn swatches(ui: &mut Ui, cx: &mut Cx, tool: Tool, palettes: &[Summary], active: Option<&str>) {
    let t = cx.tokens;
    ui.spacing_mut().item_spacing.x = 2.0 * t.spacing.grid;
    // The recent picks, newest first.
    let recent = palettes
        .iter()
        .find(|p| p.auto)
        .and_then(|p| get(cx, &p.name.clone()))
        .map(|p| p.colors)
        .unwrap_or_default();
    let shown = recent.len().min(RECENT_KEPT);
    let recent_width = if shown == 0 {
        0.0
    } else {
        RECENT_LABEL_WIDTH + shown as f32 * (RECENT + 2.0 * RING_OUTSET)
    };
    let current = current_hex(cx);
    let data = active.and_then(|name| get(cx, name));
    if let Some(data) = &data {
        let items: Vec<SwatchItem<'_>> = data
            .colors
            .iter()
            .map(|c| SwatchItem {
                color: c.color,
                name: Some(c.name.as_str()),
            })
            .collect();
        let selected = data
            .colors
            .iter()
            .position(|c| Some(&c.hex) == current.as_ref());
        // A long palette scrolls; Recent keeps its room.
        let out = ScrollArea::horizontal()
            .id_salt("anchan-tray-palette-scroll")
            .max_width((ui.available_width() - recent_width).max(0.0))
            .show(ui, |ui| {
                SwatchStrip::new(&t, &items)
                    .size(SWATCH)
                    .selected(selected)
                    .id_salt("anchan-tray-palette")
                    .show(ui)
            })
            .inner;
        if let Some(i) = out.clicked
            && let Some(color) = data.colors.get(i)
        {
            apply(cx, tool, color);
        }
        if let Some(drop) = out.dropped {
            let hex = anchan_ui_kit::widgets::swatch::describe(drop.color, None);
            add_color(cx, None, &hex);
        }
    }

    if !recent.is_empty() {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 24.0), egui::Sense::hover());
        ui.painter().vline(
            rect.center().x,
            rect.y_range(),
            Stroke::new(1.0, t.colors.border),
        );
        ui.label(
            RichText::new("Recent")
                .size(t.type_scale.caption)
                .color(t.colors.fg_dim),
        );
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, c) in recent.iter().rev().take(RECENT_KEPT).enumerate() {
            let shown = ui.push_id(("anchan-tray-recent", i), |ui| {
                Swatch::new(&t, c.color)
                    .name(Some(c.name.as_str()))
                    .size(RECENT)
                    .shape(SwatchShape::Round)
                    .show(ui)
            });
            if shown.inner.response.clicked() {
                apply(cx, tool, c);
            }
        }
    }
}
