//! The Style tab: the style of the selection ("Arrow", "1 selected") or, with nothing
//! selected, of the active drawing tool, with every option of docs/product.md §2 per kind and,
//! for a selection, "Save as default".
//!
//! It reads the state with `snap.inspect` and the tool styles from settings, and changes them
//! only through commands: `snap.annot.update` restyles the selection,
//! `snap.tool.style.set` the tool and `snap.tool.style.save` makes the selection's style its
//! tool's default. A slider drag on a selection sends one `coalesce` key, so
//! the whole drag is one undo step; on a tool it is saved once, when the drag ends.
//! [`recolor`] is the entry point for the palette tray: a swatch click recolors the selection
//! or sets the tool color.

use egui::{
    Align, CornerRadius, Id, Key, Layout, Pos2, Rect, RichText, Role, Sense, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo,
};
use serde_json::{Map, Value, json};
use shade_core::Color;
use shade_ui_kit::Tokens;
use shade_ui_kit::widgets::swatch::{Swatch, SwatchShape};
use shade_ui_kit::widgets::{Button, Card, Entry, Icon, Row, Segmented, on_fill};

use crate::dispatch::{Cx, Run};

/// The preset colors of the color rows, as in the mockup: red, orange, yellow, green, blue,
/// white and black. Annotation content, not chrome, so they are not tokens.
pub const PRESETS: [(&str, [u8; 3]); 7] = [
    ("Red", [224, 27, 36]),
    ("Orange", [255, 120, 0]),
    ("Yellow", [246, 211, 45]),
    ("Green", [46, 194, 126]),
    ("Blue", [53, 132, 228]),
    ("White", [255, 255, 255]),
    ("Black", [0, 0, 0]),
];

/// One annotation kind as the Style tab shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindInfo {
    /// The kind id (`snap.annot.add` kind, `snap.tool` value).
    pub id: &'static str,
    /// The title shown for it.
    pub name: &'static str,
    /// The hint under its options.
    pub hint: &'static str,
}

/// Every drawing kind, in rail order.
pub const KINDS: [KindInfo; 9] = [
    KindInfo {
        id: "pen",
        name: "Pen",
        hint: "Draw freehand. The wheel changes the width.",
    },
    KindInfo {
        id: "highlighter",
        name: "Highlighter",
        hint: "Hold Shift to draw a straight line.",
    },
    KindInfo {
        id: "line",
        name: "Line",
        hint: "Hold Shift to snap to 15° steps.",
    },
    KindInfo {
        id: "arrow",
        name: "Arrow",
        hint: "Hold Shift to snap to 15° steps. Drag the middle handle to bend.",
    },
    KindInfo {
        id: "rect",
        name: "Rectangle",
        hint: "Hold Shift for a square, Alt to draw from the center.",
    },
    KindInfo {
        id: "oval",
        name: "Oval",
        hint: "Hold Shift for a circle, Alt to draw from the center.",
    },
    KindInfo {
        id: "text",
        name: "Text",
        hint: "Click the image to place text. Enter adds a line.",
    },
    KindInfo {
        id: "number",
        name: "Number",
        hint: "Badges number themselves in order and renumber when one is removed.",
    },
    KindInfo {
        id: "hide",
        name: "Hide",
        hint: "Hidden pixels never appear in the export.",
    },
];

/// The kind named `id`.
pub fn kind(id: &str) -> Option<&'static KindInfo> {
    KINDS.iter().find(|k| k.id == id)
}

/// What the tab edits this frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Subject {
    /// The selected annotations: their ids, their common kind (`None` when they differ), and
    /// the style of the first one, flat (an arrow's `line` keys lifted up).
    Selection {
        ids: Vec<Value>,
        kind: Option<&'static KindInfo>,
        style: Map<String, Value>,
    },
    /// The active drawing tool and its style, flat.
    Tool {
        kind: &'static KindInfo,
        style: Map<String, Value>,
    },
    /// Nothing to style: no selection and a tool that draws nothing.
    None,
}

impl Subject {
    /// What the tab edits now, from `snap.inspect` and the settings.
    pub fn read(cx: &mut Cx) -> Subject {
        let state = cx.query("snap.inspect", json!({})).unwrap_or_default();
        let selection: Vec<Value> = state
            .get("selection")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !selection.is_empty() {
            let annotations = state
                .get("annotations")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let shapes: Vec<&Value> = selection
                .iter()
                .filter_map(|id| {
                    annotations
                        .iter()
                        .find(|a| a.get("id") == Some(id))
                        .and_then(|a| a.get("shape"))
                })
                .collect();
            let kinds: Vec<Option<&'static KindInfo>> = shapes
                .iter()
                .map(|s| s.get("kind").and_then(Value::as_str).and_then(kind))
                .collect();
            let first = kinds.first().copied().flatten();
            let same = kinds.iter().all(|k| *k == first);
            let style = match (shapes.first(), first) {
                (Some(shape), Some(k)) => flat(k.id, shape.get("style")),
                _ => Map::new(),
            };
            return Subject::Selection {
                ids: selection,
                kind: if same { first } else { None },
                style,
            };
        }
        let tool = cx
            .session()
            .settings()
            .get("snap.tool")
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let Some(k) = kind(&tool) else {
            return Subject::None;
        };
        let style = cx
            .session()
            .settings()
            .get(&format!("snap.style.{}", k.id))
            .ok();
        Subject::Tool {
            kind: k,
            style: flat(k.id, style.as_ref()),
        }
    }

    /// The kind whose options show, when there is one.
    pub fn kind(&self) -> Option<&'static KindInfo> {
        match self {
            Subject::Selection { kind, .. } => *kind,
            Subject::Tool { kind, .. } => Some(kind),
            Subject::None => None,
        }
    }

    fn style(&self) -> Option<&Map<String, Value>> {
        match self {
            Subject::Selection { style, .. } | Subject::Tool { style, .. } => Some(style),
            Subject::None => None,
        }
    }

    /// Sends a partial style: `snap.annot.update` on a selection (with `coalesce` when given),
    /// `snap.tool.style.set` on a tool.
    pub fn apply(&self, cx: &mut Cx, patch: Value, coalesce: Option<&str>) {
        match self {
            Subject::Selection { ids, .. } => {
                let mut params = json!({ "ids": ids, "style": patch });
                if let Some(key) = coalesce {
                    params["coalesce"] = json!(key);
                }
                let _ = cx.run("snap.annot.update", params);
            }
            Subject::Tool { kind, .. } => {
                let _ = cx.run(
                    "snap.tool.style.set",
                    json!({ "tool": kind.id, "style": patch }),
                );
            }
            Subject::None => {}
        }
    }
}

/// A style with an arrow's `line` keys lifted to the top, as the controls read them.
fn flat(kind: &str, style: Option<&Value>) -> Map<String, Value> {
    let mut out = style
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if kind == "arrow"
        && let Some(Value::Object(line)) = out.remove("line")
    {
        out.extend(line);
    }
    out
}

/// Recolors the selection, or sets the active tool's color: what a palette tray swatch does
/// in Snap (docs/ux-guidelines.md §2). A highlighter keeps its translucency.
pub fn recolor(cx: &mut Cx, color: Color) {
    let subject = Subject::read(cx);
    let current = subject
        .style()
        .and_then(|s| s.get("color"))
        .and_then(|v| serde_json::from_value::<Color>(v.clone()).ok());
    let color = match (subject.kind(), current) {
        (Some(k), Some(cur)) if k.id == "highlighter" => color.with_alpha(cur.a()).unwrap_or(color),
        _ => color,
    };
    subject.apply(cx, json!({ "color": color }), None);
}

/// Draws the Style tab.
pub fn show(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let region = ui.interact(
        ui.max_rect(),
        ui.scope_id().with("shade-style-tab"),
        Sense::hover(),
    );
    region.widget_info(|| WidgetInfo::labeled(Role::Group, true, "Style tab"));

    let subject = Subject::read(cx);
    header(ui, &t, &subject);
    ui.add_space(3.0 * t.spacing.grid);
    let Some(k) = subject.kind() else {
        let text = if matches!(subject, Subject::None) {
            "Select an annotation, or pick a drawing tool, to change its style."
        } else {
            "The selection mixes kinds: a color recolors them all."
        };
        if !matches!(subject, Subject::None) {
            color_row(ui, cx, &subject, "COLOR", "color");
        }
        ui.add_space(2.0 * t.spacing.grid);
        ui.label(
            RichText::new(text)
                .size(t.type_scale.caption)
                .color(t.colors.fg_dim),
        );
        return;
    };
    options(ui, cx, &subject, k);
    ui.add_space(2.0 * t.spacing.grid);
    ui.label(
        RichText::new(k.hint)
            .size(t.type_scale.caption)
            .color(t.colors.fg_dim),
    );
}

/// The title row: the kind (or "Style") and, for a selection, "N selected" at the end.
fn header(ui: &mut Ui, t: &Tokens, subject: &Subject) {
    let title = match subject {
        Subject::Selection { kind: Some(k), .. } | Subject::Tool { kind: k, .. } => k.name,
        Subject::Selection { kind: None, .. } => "Mixed",
        Subject::None => "Nothing selected",
    };
    let trailing = match subject {
        Subject::Selection { ids, .. } => format!("{} selected", ids.len()),
        Subject::Tool { .. } => "New annotations".into(),
        Subject::None => String::new(),
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .size(t.type_scale.title)
                .strong()
                .color(t.colors.fg),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(trailing)
                    .size(t.type_scale.caption)
                    .color(t.colors.fg_dim),
            );
        });
    });
}

/// The options of one kind, in the order of the mockup.
fn options(ui: &mut Ui, cx: &mut Cx, subject: &Subject, k: &KindInfo) {
    let style = subject.style().cloned().unwrap_or_default();
    let num = |key: &str, default: f64| style.get(key).and_then(Value::as_f64).unwrap_or(default);
    let text = |key: &str| {
        style
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let g = cx.tokens.spacing.grid;
    match k.id {
        "pen" | "highlighter" | "line" | "arrow" | "rect" | "oval" => {
            color_row(ui, cx, subject, "COLOR", "color");
            let max = if k.id == "highlighter" { 64.0 } else { 40.0 };
            slider(
                ui,
                cx,
                subject,
                Spec::px("Width", "width", 1.0, max),
                num("width", 4.0),
            );
            if k.id != "pen" && k.id != "highlighter" {
                choice(ui, cx, subject, "Line", "dash", &DASH, &text("dash"));
            }
            if k.id == "arrow" {
                choice(ui, cx, subject, "Heads", "heads", &HEADS, &text("heads"));
                choice(ui, cx, subject, "Path", "path", &PATHS, &text("path"));
            }
            if k.id == "rect" || k.id == "oval" {
                fill_row(ui, cx, subject, style.get("fill"));
            }
            if k.id == "rect" {
                slider(
                    ui,
                    cx,
                    subject,
                    Spec::px("Corners", "radius", 0.0, 64.0),
                    num("radius", 0.0),
                );
            }
            let mut switches = Vec::new();
            if k.id == "line" || k.id == "arrow" {
                switches.push(("Contrast outline", "outline"));
                switches.push(("Drop shadow", "shadow"));
            }
            ui.add_space(g);
            switch_card(ui, cx, subject, &style, &switches);
        }
        "text" => {
            color_row(ui, cx, subject, "COLOR", "color");
            font_entry(ui, cx, subject, &text("font"));
            slider(
                ui,
                cx,
                subject,
                Spec::px("Size", "size", 8.0, 200.0),
                num("size", 24.0),
            );
            choice(ui, cx, subject, "Align", "align", &ALIGN, &text("align"));
            let background = text("background");
            choice(
                ui,
                cx,
                subject,
                "Background",
                "background",
                &BACKGROUND,
                &background,
            );
            if !background.is_empty() && background != "none" {
                color_row(ui, cx, subject, "BACKGROUND COLOR", "background_color");
                slider(
                    ui,
                    cx,
                    subject,
                    Spec {
                        name: "Opacity",
                        key: "background_opacity",
                        min: 0.0,
                        max: 100.0,
                        scale: 100.0,
                        unit: "%",
                    },
                    num("background_opacity", 1.0) * 100.0,
                );
                if background == "box" {
                    slider(
                        ui,
                        cx,
                        subject,
                        Spec::px("Corners", "radius", 0.0, 64.0),
                        num("radius", 6.0),
                    );
                }
            }
            ui.add_space(g);
            switch_card(
                ui,
                cx,
                subject,
                &style,
                &[("Bold", "bold"), ("Italic", "italic")],
            );
        }
        "number" => {
            color_row(ui, cx, subject, "COLOR", "color");
            color_row(ui, cx, subject, "NUMBER COLOR", "text_color");
            slider(
                ui,
                cx,
                subject,
                Spec::px("Size", "size", 16.0, 128.0),
                num("size", 32.0),
            );
            ui.add_space(g);
            switch_card(ui, cx, subject, &style, &[]);
        }
        "hide" => {
            let mode = text("mode");
            choice(ui, cx, subject, "Mode", "mode", &HIDE_MODES, &mode);
            if mode == "redact" {
                color_row(ui, cx, subject, "COLOR", "color");
            } else {
                slider(
                    ui,
                    cx,
                    subject,
                    Spec {
                        name: "Strength",
                        key: "strength",
                        min: 0.0,
                        max: 100.0,
                        scale: 1.0,
                        unit: "",
                    },
                    num("strength", 50.0),
                );
            }
            choice(
                ui,
                cx,
                subject,
                "Shape",
                "shape",
                &HIDE_SHAPES,
                &text("shape"),
            );
            ui.add_space(g);
            switch_card(ui, cx, subject, &style, &[]);
        }
        _ => {}
    }
}

/// Segment labels and their style values.
type Choices = [(&'static str, &'static str)];

const DASH: [(&str, &str); 3] = [
    ("Solid", "solid"),
    ("Dashed", "dashed"),
    ("Dotted", "dotted"),
];
const HEADS: [(&str, &str); 3] = [("None", "none"), ("End", "end"), ("Both", "both")];
const PATHS: [(&str, &str); 3] = [
    ("Straight", "straight"),
    ("Curved", "curved"),
    ("Elbow", "elbow"),
];
const ALIGN: [(&str, &str); 3] = [("Left", "left"), ("Center", "center"), ("Right", "right")];
const BACKGROUND: [(&str, &str); 4] = [
    ("None", "none"),
    ("Pill", "pill"),
    ("Box", "box"),
    ("Outline", "outline"),
];
const HIDE_MODES: [(&str, &str); 3] = [
    ("Blur", "blur"),
    ("Pixelate", "pixelate"),
    ("Redact", "redact"),
];
const HIDE_SHAPES: [(&str, &str); 3] = [
    ("Rectangle", "rect"),
    ("Rounded", "rounded"),
    ("Ellipse", "ellipse"),
];

/// A small caps section label.
fn caption(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(t.type_scale.caption)
            .color(t.colors.fg_dim),
    );
}

/// A section label with a value at the end (`WIDTH ... 5 px`).
fn caption_value(ui: &mut Ui, t: &Tokens, text: &str, value: &str) {
    ui.horizontal(|ui| {
        caption(ui, t, text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .size(t.type_scale.caption)
                    .color(t.colors.fg),
            );
        });
    });
}

/// A labelled segmented control over `choices`, setting `key`.
fn choice(
    ui: &mut Ui,
    cx: &mut Cx,
    subject: &Subject,
    label: &str,
    key: &str,
    choices: &Choices,
    current: &str,
) {
    let t = cx.tokens;
    caption(ui, &t, label);
    let labels: Vec<&str> = choices.iter().map(|(l, _)| *l).collect();
    let before = choices.iter().position(|(_, v)| *v == current).unwrap_or(0);
    let mut index = before;
    let changed = ui
        .add(Segmented::new(&t, ("shade-style", key), &mut index, &labels).expand())
        .changed();
    if changed
        && index != before
        && let Some((_, value)) = choices.get(index)
    {
        subject.apply(cx, json!({ (key): value }), None);
    }
    ui.add_space(2.0 * t.spacing.grid);
}

/// The color of `key` in `style`.
fn color_of(style: Option<&Map<String, Value>>, key: &str) -> Option<Color> {
    style
        .and_then(|s| s.get(key))
        .and_then(|v| serde_json::from_value::<Color>(v.clone()).ok())
}

/// A preset as a color, with `alpha` kept (a highlighter stays translucent).
fn preset(rgb: [u8; 3], alpha: f64) -> Color {
    let c = Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255);
    c.with_alpha(alpha).unwrap_or(c)
}

/// Whether two colors show the same RGB.
fn same_rgb(a: Color, b: Color) -> bool {
    a.to_rgba8()[..3] == b.to_rgba8()[..3]
}

/// A labelled row of preset swatches and "+" (a custom color as text) setting `key`.
fn color_row(ui: &mut Ui, cx: &mut Cx, subject: &Subject, label: &str, key: &str) {
    let t = cx.tokens;
    caption(ui, &t, label);
    let current = color_of(subject.style(), key);
    let alpha = current.map_or(1.0, |c| c.a());
    let custom_id = ui.scope_id().with(("shade-style-custom", key));
    let mut chosen = None;
    let mut open = ui.data(|d| d.get_temp::<bool>(custom_id)).unwrap_or(false);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (name, rgb) in PRESETS {
            let color = preset(rgb, alpha);
            let selected = current.is_some_and(|c| same_rgb(c, color));
            let out = Swatch::new(&t, color)
                .name(Some(name))
                .size(28.0)
                .shape(SwatchShape::Round)
                .selected(selected)
                .show(ui);
            if out.response.clicked() {
                chosen = Some(json!(color));
            }
            if let Some(dropped) = out.dropped {
                chosen = Some(json!(dropped));
            }
        }
        ui.add_space(t.spacing.grid);
        let name = format!("Custom {}", label.to_lowercase());
        if ui.add(Button::icon(&t, Icon::Plus, name)).clicked() {
            open = !open;
        }
    });
    if open {
        let text_id = custom_id.with("text");
        let mut text = ui
            .data(|d| d.get_temp::<String>(text_id))
            .unwrap_or_default();
        let response = ui.add(
            Entry::new(&t, &mut text, format!("{} hex", label.to_lowercase()))
                .hint("#3584e4")
                .monospace(),
        );
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if entered && !text.trim().is_empty() {
            // The engine parses the text (hex or rgb()); a bad value comes back as a toast.
            chosen = Some(json!(text.trim()));
            open = false;
            text.clear();
        }
        ui.data_mut(|d| d.insert_temp(text_id, text));
    }
    ui.data_mut(|d| d.insert_temp(custom_id, open));
    if let Some(color) = chosen {
        subject.apply(cx, json!({ (key): color }), None);
    }
    ui.add_space(2.0 * t.spacing.grid);
}

/// The FILL row of a rectangle or oval: "No fill" then the presets.
fn fill_row(ui: &mut Ui, cx: &mut Cx, subject: &Subject, fill: Option<&Value>) {
    let t = cx.tokens;
    caption(ui, &t, "Fill");
    let current = fill
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::from_value::<Color>(v.clone()).ok());
    let mut chosen: Option<Value> = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let none = ui.add(
            Button::new(&t, "No fill")
                .selected(current.is_none())
                .min_width(44.0),
        );
        if none.clicked() && current.is_some() {
            chosen = Some(Value::Null);
        }
        ui.add_space(t.spacing.grid);
        for (name, rgb) in PRESETS {
            let color = preset(rgb, 1.0);
            let selected = current.is_some_and(|c| same_rgb(c, color));
            let label = format!("{name} fill");
            let out = Swatch::new(&t, color)
                .name(Some(&label))
                .size(24.0)
                .shape(SwatchShape::Round)
                .selected(selected)
                .show(ui);
            if out.response.clicked() {
                chosen = Some(json!(color));
            }
        }
    });
    if let Some(fill) = chosen {
        subject.apply(cx, json!({ "fill": fill }), None);
    }
    ui.add_space(2.0 * t.spacing.grid);
}

/// The FONT entry of a text: the family name, applied when the entry loses focus.
fn font_entry(ui: &mut Ui, cx: &mut Cx, subject: &Subject, current: &str) {
    let t = cx.tokens;
    caption(ui, &t, "Font");
    let id = ui.scope_id().with("shade-style-font");
    let mut text = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| current.to_owned());
    let response = ui.add(Entry::new(&t, &mut text, "Font").hint("Default sans-serif"));
    if response.lost_focus() {
        if text != current {
            subject.apply(cx, json!({ "font": text.trim() }), None);
        }
        ui.data_mut(|d| d.remove::<String>(id));
    } else if response.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
    ui.add_space(2.0 * t.spacing.grid);
}

/// The card of the kind's own switches at the end, then "Save as default" for a selection.
fn switch_card(
    ui: &mut Ui,
    cx: &mut Cx,
    subject: &Subject,
    style: &Map<String, Value>,
    switches: &[(&str, &str)],
) {
    let t = cx.tokens;
    let mut values: Vec<bool> = switches
        .iter()
        .map(|(_, key)| style.get(*key).and_then(Value::as_bool).unwrap_or(false))
        .collect();
    let mut flipped = None;
    if !switches.is_empty() {
        Card::new(&t).show(ui, |card| {
            for (i, ((title, _), on)) in switches.iter().zip(values.iter_mut()).enumerate() {
                if card.row(Row::new(*title).switch(on)).changed() {
                    flipped = Some(i);
                }
            }
        });
    }
    if let Some(i) = flipped
        && let (Some((_, key)), Some(on)) = (switches.get(i), values.get(i))
    {
        subject.apply(cx, json!({ (*key): *on }), None);
    }
    if matches!(subject, Subject::Selection { .. }) {
        if !switches.is_empty() {
            ui.add_space(2.0 * t.spacing.grid);
        }
        save_default(ui, cx);
    }
}

/// "Save as default": a one-shot `snap.tool.style.save`. It is disabled while the selection
/// already has its tool's style, so a press shows as the button greying out, with a toast.
fn save_default(ui: &mut Ui, cx: &mut Cx) {
    let t = cx.tokens;
    let enabled = cx.enabled("snap.tool.style.save");
    let button = Button::new(&t, "Save as default")
        .raised()
        .min_width(ui.available_width());
    let response = ui
        .add_enabled(enabled, button)
        .on_hover_text("Make this style the tool's default for new annotations")
        .on_disabled_hover_text("This is already the tool's default style");
    if response.clicked() && matches!(cx.run("snap.tool.style.save", json!({})), Run::Done(_)) {
        cx.toast_icon(Icon::Check, "Saved as default");
    }
    ui.add_space(2.0 * t.spacing.grid);
}

/// A numeric style option on a slider.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spec {
    /// The label and accessible name.
    name: &'static str,
    /// The style key it sets.
    key: &'static str,
    /// The slider's range, in shown units.
    min: f64,
    max: f64,
    /// Shown units per style unit (100 for an opacity shown in percent).
    scale: f64,
    /// The unit after the value.
    unit: &'static str,
}

impl Spec {
    const fn px(name: &'static str, key: &'static str, min: f64, max: f64) -> Spec {
        Spec {
            name,
            key,
            min,
            max,
            scale: 1.0,
            unit: " px",
        }
    }
}

/// The slider's state while a drag runs: the shown value and the drag's coalesce key.
#[derive(Debug, Clone)]
struct SliderDrag {
    value: f64,
    coalesce: String,
}

/// Formats a slider value with its unit: `5 px`, `0.5 px`, `80%`.
fn format_value(v: f64, unit: &str) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{v:.0}{unit}")
    } else {
        format!("{v:.1}{unit}")
    }
}

/// A labelled value slider (docs/ux-guidelines.md §5): an accent-filled pill track and a
/// round knob. A drag on a selection sends `snap.annot.update` with one coalesce key per drag
/// (one undo step); on a tool it saves the style once, when the drag ends. Left and Right
/// step it by one while it has focus.
fn slider(ui: &mut Ui, cx: &mut Cx, subject: &Subject, spec: Spec, current: f64) {
    let t = cx.tokens;
    let c = &t.colors;
    let id = ui.scope_id().with(("shade-style-slider", spec.key));
    let drag: Option<SliderDrag> = ui.data(|d| d.get_temp(id));
    let shown = drag.as_ref().map_or(current, |d| d.value);
    caption_value(ui, &t, spec.name, &format_value(shown, spec.unit));

    let knob = 20.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), knob), Sense::hover());
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let span = (spec.max - spec.min).max(f64::EPSILON);
    let x0 = rect.min.x + knob / 2.0;
    let x1 = rect.max.x - knob / 2.0;
    let value_at = |x: f32| {
        let f = f64::from(((x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0));
        (spec.min + f * span).round()
    };
    let name = spec.name;
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Slider, true, name);
        info.value = Some(shown);
        info
    });

    let mut send: Option<(f64, Option<String>)> = None;
    let mut next = drag.clone();
    if response.drag_started() {
        let counter_id = Id::unique("shade-style-drag-counter");
        let n = ui.data_mut(|d| {
            let n = d.get_temp::<u64>(counter_id).unwrap_or(0) + 1;
            d.insert_temp(counter_id, n);
            n
        });
        next = Some(SliderDrag {
            value: shown,
            coalesce: format!("style.{}.{n}", spec.key),
        });
    }
    if response.dragged()
        && let (Some(pos), Some(d)) = (response.interact_pointer_pos(), next.as_mut())
    {
        let v = value_at(pos.x);
        if (v - d.value).abs() > f64::EPSILON {
            d.value = v;
            if matches!(subject, Subject::Selection { .. }) {
                send = Some((v, Some(d.coalesce.clone())));
            }
        }
    }
    if response.drag_stopped() {
        if let Some(d) = next.take()
            && matches!(subject, Subject::Tool { .. })
            && (d.value - current).abs() > f64::EPSILON
        {
            send = Some((d.value, None));
        }
    } else if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let v = value_at(pos.x);
        if (v - current).abs() > f64::EPSILON {
            send = Some((v, None));
        }
    }
    if response.has_focus() && next.is_none() {
        let step = ui.input(|i| {
            if i.key_pressed(Key::ArrowRight) {
                1.0
            } else if i.key_pressed(Key::ArrowLeft) {
                -1.0
            } else {
                0.0
            }
        });
        if step != 0.0 {
            let v = (current + step).clamp(spec.min, spec.max);
            send = Some((v, None));
        }
    }
    match &next {
        Some(d) => ui.data_mut(|m| {
            m.insert_temp(id, d.clone());
        }),
        None => ui.data_mut(|m| {
            m.remove::<SliderDrag>(id);
        }),
    }
    if let Some((v, coalesce)) = send {
        let v = v.clamp(spec.min, spec.max) / spec.scale;
        subject.apply(cx, json!({ (spec.key): v }), coalesce.as_deref());
    }

    // Paint: track, accent fill up to the knob, knob with a soft shadow and a ring.
    let f = ((shown - spec.min) / span).clamp(0.0, 1.0) as f32;
    let knob_x = x0 + f * (x1 - x0);
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 6.0));
    let radius = CornerRadius::same(3);
    let painter = ui.painter();
    painter.rect_filled(track, radius, c.fg.gamma_multiply(0.15));
    let filled = Rect::from_min_max(track.min, Pos2::new(knob_x, track.max.y));
    painter.rect_filled(filled, radius, c.accent_bg);
    let center = Pos2::new(knob_x, rect.center().y);
    let body = Rect::from_center_size(center, Vec2::splat(knob));
    let round = CornerRadius::same((knob / 2.0) as u8);
    painter.add(t.shadows.small.as_shape(body, round));
    painter.circle_filled(center, knob / 2.0, on_fill(&t));
    painter.circle_stroke(center, knob / 2.0, Stroke::new(1.0, c.border));
    if response.has_focus() {
        painter.rect_stroke(
            body.expand(2.0),
            round,
            Stroke::new(2.0, c.accent_fg.gamma_multiply(0.5)),
            StrokeKind::Outside,
        );
    }
    ui.add_space(2.0 * t.spacing.grid);
}
