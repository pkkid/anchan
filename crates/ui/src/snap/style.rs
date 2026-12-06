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

use anchan_core::Color;
use anchan_ui_kit::Tokens;
use anchan_ui_kit::widgets::swatch::{Swatch, SwatchShape};
use anchan_ui_kit::widgets::{Button, Card, Entry, Icon, Row, Segmented};
use egui::{Align, Layout, RichText, Role, Sense, Ui, WidgetInfo};
use serde_json::{Map, Value, json};

use super::controls::{ColorRow, ColorSource, Slider, caption, format_value, note, same_rgb};
use crate::dispatch::{Cx, Run};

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
        let settings = cx.session().settings();
        let tool = settings.get("snap.tool").ok();
        let Some(k) = tool.as_ref().and_then(Value::as_str).and_then(kind) else {
            return Subject::None;
        };
        let style = settings.get(&format!("snap.style.{}", k.id)).ok();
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

    /// The flat style the controls read, when there is one.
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
    let current = color_of(subject.style(), "color");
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
        ui.scope_id().with("anchan-style-tab"),
        Sense::hover(),
    );
    region.widget_info(|| WidgetInfo::labeled(Role::Group, true, "Style tab"));

    let subject = Subject::read(cx);
    header(ui, &t, &subject);
    ui.add_space(3.0 * t.spacing.grid);
    let hint = match subject.kind() {
        Some(k) => {
            options(ui, cx, &subject, k);
            k.hint
        }
        None if matches!(subject, Subject::None) => {
            "Select an annotation, or pick a drawing tool, to change its style."
        }
        None => {
            color_row(ui, cx, &subject, "COLOR", "color");
            "The selection mixes kinds: a color recolors them all."
        }
    };
    ui.add_space(2.0 * t.spacing.grid);
    note(ui, &t, hint);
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
        .add(Segmented::new(&t, ("anchan-style", key), &mut index, &labels).expand())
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
    style.and_then(|s| s.get(key)).and_then(color_value)
}

/// A color style value (`null` or anything else is none).
fn color_value(v: &Value) -> Option<Color> {
    serde_json::from_value(v.clone()).ok()
}

/// The setting naming the palette the color rows offer; empty for the basic colors.
pub const COLORS_KEY: &str = "snap.colors";

/// What the color rows offer: the palette [`COLORS_KEY`] names, or the basic colors when it
/// is empty or names a palette that is gone.
pub(crate) fn color_source(cx: &mut Cx) -> ColorSource {
    let palettes: Vec<String> = crate::palette_tray::list(cx, None)
        .into_iter()
        .map(|p| p.name)
        .collect();
    let wanted = cx
        .query("settings.get", json!({ "key": COLORS_KEY }))
        .ok()
        .and_then(|v| v.get("value").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_default();
    let mut source = ColorSource::basic(palettes);
    let Some(at) = source.names.iter().skip(1).position(|n| *n == wanted) else {
        return source;
    };
    if let Some(palette) = crate::palette_tray::get(cx, &wanted) {
        source.chosen = at + 1;
        source.colors = palette
            .colors
            .into_iter()
            .map(|c| {
                let name = if c.name.is_empty() { c.hex } else { c.name };
                (name, c.color)
            })
            .collect();
    }
    source
}

/// The colors dropdown above the first color row; a choice is saved to [`COLORS_KEY`] and
/// shows from the next frame.
pub(crate) fn color_dropdown(ui: &mut Ui, cx: &mut Cx, source: &ColorSource) {
    let t = cx.tokens;
    if let Some(name) = source.dropdown(ui, &t) {
        let value = if name == super::controls::BASIC {
            ""
        } else {
            name.as_str()
        };
        let _ = cx.run("settings.set", json!({ "key": COLORS_KEY, "value": value }));
    }
}

/// A labelled row of the color source's swatches and "+" (a custom color as text, which the
/// engine parses: a bad value comes back as a toast) setting `key`.
fn color_row(ui: &mut Ui, cx: &mut Cx, subject: &Subject, label: &str, key: &str) {
    let t = cx.tokens;
    let current = color_of(subject.style(), key);
    let source = color_source(cx);
    color_dropdown(ui, cx, &source);
    let mut typed = None;
    let picked = ColorRow {
        source: &source,
        id: ui.scope_id().with(("anchan-style-custom", key)),
        label,
        current,
        alpha: current.map_or(1.0, |c| c.a()),
        size: 28.0,
        prefixed: false,
    }
    .show(ui, &t, |text| {
        typed = Some(json!(text));
        true
    });
    if let Some(color) = typed.or_else(|| picked.map(|c| json!(c))) {
        subject.apply(cx, json!({ (key): color }), None);
    }
    ui.add_space(2.0 * t.spacing.grid);
}

/// The FILL row of a rectangle or oval: "No fill" then the color source's colors.
fn fill_row(ui: &mut Ui, cx: &mut Cx, subject: &Subject, fill: Option<&Value>) {
    let t = cx.tokens;
    let source = color_source(cx);
    caption(ui, &t, "Fill");
    let current = fill.and_then(color_value);
    let mut chosen: Option<Value> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::new(0.0, t.spacing.grid);
        let none = ui.add(
            Button::new(&t, "No fill")
                .selected(current.is_none())
                .min_width(44.0),
        );
        if none.clicked() && current.is_some() {
            chosen = Some(Value::Null);
        }
        ui.add_space(t.spacing.grid);
        for (name, color) in &source.colors {
            let color = color.with_alpha(1.0).unwrap_or(*color);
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
    let id = ui.scope_id().with("anchan-style-font");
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
    /// A width or size in pixels.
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

/// A value slider for `spec`. A drag on a selection sends `snap.annot.update` with one
/// coalesce key per drag (one undo step); on a tool it saves the style once, when the drag
/// ends.
fn slider(ui: &mut Ui, cx: &mut Cx, subject: &Subject, spec: Spec, current: f64) {
    let t = cx.tokens;
    let (send, _) = Slider {
        id: ui.scope_id().with(("anchan-style-slider", spec.key)),
        name: spec.name,
        min: spec.min,
        max: spec.max,
        what: &format!("style.{}", spec.key),
        live: matches!(subject, Subject::Selection { .. }),
        trailing: 0.0,
    }
    .show(ui, &t, current, |v| format_value(v, spec.unit));
    if let Some(s) = send {
        let v = s.value / spec.scale;
        subject.apply(cx, json!({ (spec.key): v }), s.coalesce.as_deref());
    }
    ui.add_space(2.0 * t.spacing.grid);
}
