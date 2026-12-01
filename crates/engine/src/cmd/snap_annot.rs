//! The `snap.annot` area: add, edit, move, delete, restack, select and clear annotations, and
//! choose a tool and its default style (docs/commands.md, snap.annot).
//!
//! Every document edit is one `shade_doc::Op` through [`snap::apply`], so it is one step on the
//! Doc undo stack; `update` and `move` with a `coalesce` key join the step on top, so a drag is
//! one step. Selection, the active tool and tool styles are not on the undo stack: the
//! selection lives in [`crate::snap::SnapState`] for this session, and the tool and its styles
//! are settings (`snap.tool`, `snap.style.<kind>`), so they survive a restart.
//!
//! Styles in params are partial: the keys given are laid over the tool's style (for `add` and
//! `snap.tool.style.set`) or the annotation's own (for `update`), and the result is checked as
//! the kind's typed style. An arrow's stroke keys (`color`, `width`, ...) may be given flat;
//! they go into its `line`.

use std::collections::HashSet;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use shade_core::{AnnotationId, Error};
use shade_doc::{Annotation, AnnotationKind, Op, ReorderTo, Shape};

use crate::session::Session;
use crate::settings::{self, SNAP_TOOLS};
use crate::snap::{self, needs_document};
use crate::spec::{
    CmdError, CommandSpec, Disabled, Effect, History, Needs, NoParams, ParamsSpec, always, parse,
};

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "snap.annot.add",
        label: "Add annotation",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<AddParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: needs_document,
        run: add,
    },
    CommandSpec {
        id: "snap.annot.update",
        label: "Edit annotation",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<UpdateParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: needs_document,
        run: update,
    },
    CommandSpec {
        id: "snap.annot.move",
        label: "Move",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<MoveParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: needs_document,
        run: move_by,
    },
    CommandSpec {
        id: "snap.annot.delete",
        label: "Delete",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<IdsParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: needs_document,
        run: delete,
    },
    CommandSpec {
        id: "snap.annot.reorder",
        label: "Reorder",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<ReorderParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: needs_document,
        run: reorder,
    },
    CommandSpec {
        id: "snap.annot.select",
        label: "Select",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<SelectParams>(),
        effect: Effect::Query,
        history: History::None,
        needs: Needs::Headless,
        enabled: needs_document,
        run: select,
    },
    CommandSpec {
        id: "snap.annot.clear",
        label: "Remove all annotations",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::Doc,
        needs: Needs::Headless,
        enabled: has_annotations,
        run: clear,
    },
    CommandSpec {
        id: "snap.tool.set",
        label: "Choose tool",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<ToolParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: tool_set,
    },
    CommandSpec {
        id: "snap.tool.style.set",
        label: "Set tool default style",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<ToolStyleParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: always,
        run: tool_style_set,
    },
    CommandSpec {
        id: "snap.tool.style.save",
        label: "Save as default",
        menu: "",
        keys: &[],
        params: ParamsSpec::of::<NoParams>(),
        effect: Effect::Write,
        history: History::None,
        needs: Needs::Headless,
        enabled: has_new_default,
        run: tool_style_save,
    },
];

/// `snap.annot.add`: a new annotation on top of the others.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddParams {
    /// What to draw.
    kind: AnnotationKind,
    /// Where, in source pixels: `{ points }` for pen and highlighter, `{ start, end }` for a
    /// line, `{ start, end, control? }` for an arrow, `{ rect }` for rect, oval and hide,
    /// `{ origin }` for text and `{ center }` for a number.
    geometry: Map<String, Value>,
    /// Style keys laid over the tool's style. Default: the tool's style as it is.
    #[serde(default)]
    style: Option<Map<String, Value>>,
    /// The text of a text annotation. Default empty.
    #[serde(default)]
    text: Option<String>,
}

/// `snap.annot.update`: change the style, geometry or text of annotations.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateParams {
    /// Which annotations.
    ids: Vec<AnnotationId>,
    /// Style keys laid over each annotation's own style.
    #[serde(default)]
    style: Option<Map<String, Value>>,
    /// Geometry keys to replace, as in `snap.annot.add`. One annotation only.
    #[serde(default)]
    geometry: Option<Map<String, Value>>,
    /// New text. Text annotations only.
    #[serde(default)]
    text: Option<String>,
    /// Drag key: changes with the same key in a row are one undo step.
    #[serde(default)]
    #[allow(dead_code)] // the history reads it from the raw params
    coalesce: Option<String>,
}

/// `snap.annot.move`: shift annotations.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MoveParams {
    /// Which annotations.
    ids: Vec<AnnotationId>,
    /// Horizontal offset, source pixels.
    dx: f64,
    /// Vertical offset, source pixels.
    dy: f64,
    /// Drag key: moves with the same key in a row are one undo step.
    #[serde(default)]
    #[allow(dead_code)] // the history reads it from the raw params
    coalesce: Option<String>,
}

/// `snap.annot.delete`: annotations to act on.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct IdsParams {
    /// Which annotations.
    ids: Vec<AnnotationId>,
}

/// A named place in the stack for `snap.annot.reorder`.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Place {
    /// To the top.
    Front,
    /// To the bottom.
    Back,
    /// Up past the next annotation.
    Forward,
    /// Down past the previous annotation.
    Backward,
}

/// Where `snap.annot.reorder` moves annotations: a place, or an index among the others.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(untagged)]
enum To {
    /// `front`, `back`, `forward` or `backward`.
    Place(Place),
    /// The index (0 is the bottom) the first of them takes among the other annotations.
    Index(usize),
}

impl From<To> for ReorderTo {
    fn from(to: To) -> ReorderTo {
        match to {
            To::Place(Place::Front) => ReorderTo::Front,
            To::Place(Place::Back) => ReorderTo::Back,
            To::Place(Place::Forward) => ReorderTo::Forward,
            To::Place(Place::Backward) => ReorderTo::Backward,
            To::Index(i) => ReorderTo::Index(i),
        }
    }
}

/// `snap.annot.reorder`: restack annotations, keeping their order among themselves.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReorderParams {
    /// Which annotations.
    ids: Vec<AnnotationId>,
    /// Where they go.
    to: To,
}

/// `snap.annot.select`: the new selection.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SelectParams {
    /// The selected annotations; empty clears the selection.
    ids: Vec<AnnotationId>,
}

/// `snap.tool.set`: the active tool.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ToolParams {
    /// select, pen, highlighter, line, arrow, rect, oval, text, number, hide, crop or
    /// eyedropper.
    tool: String,
}

/// `snap.tool.style.set`: a drawing tool's default style.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ToolStyleParams {
    /// The drawing tool: an annotation kind.
    tool: AnnotationKind,
    /// Style keys laid over the tool's current style.
    style: Map<String, Value>,
}

// ---------------------------------------------------------------------------------------------
// Shapes as JSON.

/// The geometry keys each kind takes.
fn geometry_keys(kind: AnnotationKind) -> &'static [&'static str] {
    match kind {
        AnnotationKind::Pen | AnnotationKind::Highlighter => &["points"],
        AnnotationKind::Line => &["start", "end"],
        AnnotationKind::Arrow => &["start", "end", "control"],
        AnnotationKind::Rect | AnnotationKind::Oval | AnnotationKind::Hide => &["rect"],
        AnnotationKind::Text => &["origin"],
        AnnotationKind::Number => &["center"],
    }
}

fn kind_name(kind: AnnotationKind) -> String {
    json!(kind).as_str().unwrap_or("annotation").to_owned()
}

/// Lays the `geometry` keys over `shape` (a serialized shape object).
fn merge_geometry(
    kind: AnnotationKind,
    shape: &mut Map<String, Value>,
    geometry: &Map<String, Value>,
) -> Result<(), Error> {
    let keys = geometry_keys(kind);
    for (k, v) in geometry {
        if !keys.contains(&k.as_str()) {
            return Err(Error::bad_params(format!(
                "a {} takes geometry {}, not `{k}`",
                kind_name(kind),
                keys.join(", ")
            )));
        }
        shape.insert(k.clone(), v.clone());
    }
    Ok(())
}

/// `base` (a serialized style of `kind`) with the `patch` keys laid over it. An arrow's flat
/// stroke keys go into its `line`.
pub(crate) fn merge_style(
    kind: AnnotationKind,
    base: &Value,
    patch: &Map<String, Value>,
) -> Value {
    const ARROW_OWN: &[&str] = &["line", "heads", "path"];
    let mut out = base.as_object().cloned().unwrap_or_default();
    for (k, v) in patch {
        let v = &color_text(k, v);
        let into_line = kind == AnnotationKind::Arrow && !ARROW_OWN.contains(&k.as_str());
        if into_line && let Some(Value::Object(line)) = out.get_mut("line") {
            line.insert(k.clone(), v.clone());
            continue;
        }
        if k == "line"
            && let (Some(Value::Object(line)), Value::Object(p)) = (out.get_mut("line"), v)
        {
            for (lk, lv) in p {
                line.insert(lk.clone(), color_text(lk, lv));
            }
            continue;
        }
        out.insert(k.clone(), v.clone());
    }
    Value::Object(out)
}

/// The style keys that hold a color.
const COLOR_KEYS: &[&str] = &["color", "fill", "text_color", "background_color"];

/// A color given as text (`#3584e4`, `rgb(...)`, a palette color) turned into the model's
/// color object; anything else as given, for the typed check to judge.
fn color_text(key: &str, value: &Value) -> Value {
    if COLOR_KEYS.contains(&key)
        && let Some(text) = value.as_str()
        && let Ok(parsed) = shade_color::parse(text)
        && let Ok(color) = serde_json::to_value(parsed.color)
    {
        return color;
    }
    value.clone()
}

/// Reads a serialized shape back, refusing anything the typed model refuses.
fn to_shape(kind: AnnotationKind, shape: Map<String, Value>) -> Result<Shape, Error> {
    serde_json::from_value(Value::Object(shape))
        .map_err(|e| Error::bad_params(format!("bad {}: {e}", kind_name(kind))))
}

fn shape_object(shape: &Shape) -> Result<Map<String, Value>, Error> {
    match serde_json::to_value(shape) {
        Ok(Value::Object(m)) => Ok(m),
        _ => Err(Error::internal("an annotation did not serialize to an object")),
    }
}

/// The tool style of `kind` from settings.
fn tool_style(session: &Session, kind: AnnotationKind) -> Result<Value, Error> {
    session.settings().get(settings::style_key_of(kind))
}

// ---------------------------------------------------------------------------------------------
// Commands.

fn add(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: AddParams = parse(params)?;
    let kind = p.kind;
    let base = tool_style(session, kind)?;
    let style = match &p.style {
        Some(patch) => merge_style(kind, &base, patch),
        None => base,
    };
    let mut shape = Map::new();
    shape.insert("kind".into(), json!(kind));
    merge_geometry(kind, &mut shape, &p.geometry)?;
    shape.insert("style".into(), style);
    match (kind, p.text) {
        (AnnotationKind::Text, text) => {
            shape.insert("text".into(), json!(text.unwrap_or_default()));
        }
        (_, Some(_)) => {
            return Err(Error::bad_params(format!(
                "a {} has no text",
                kind_name(kind)
            )));
        }
        (_, None) => {}
    }
    let shape = to_shape(kind, shape)?;
    let doc = session
        .snap()
        .document()
        .ok_or_else(|| Error::new(shade_core::ErrorCode::Disabled, "No image is open"))?;
    let id = doc
        .next_annotation_id()
        .ok_or_else(|| Error::bad_params("this document has run out of annotation ids"))?;
    let index = doc.annotations().len();
    snap::apply(
        session,
        Op::Add {
            index,
            annotation: Annotation { id, shape },
        },
    )?;
    let mut out = session.snap().to_json();
    out["id"] = json!(id);
    Ok(out)
}

/// Fails unless `ids` is non-empty and has no repeats. Presence is checked by the document.
fn check_ids(ids: &[AnnotationId]) -> Result<(), Error> {
    if ids.is_empty() {
        return Err(Error::bad_params("no annotations given"));
    }
    let mut seen = HashSet::with_capacity(ids.len());
    for id in ids {
        if !seen.insert(*id) {
            return Err(Error::bad_params(format!("annotation {id} is listed twice")));
        }
    }
    Ok(())
}

fn update(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: UpdateParams = parse(params)?;
    check_ids(&p.ids)?;
    if p.geometry.is_some() && p.ids.len() != 1 {
        return Err(Error::bad_params("geometry changes one annotation at a time"));
    }
    let doc = session
        .snap()
        .document()
        .ok_or_else(|| Error::new(shade_core::ErrorCode::Disabled, "No image is open"))?;
    let mut ops = Vec::with_capacity(p.ids.len());
    for &id in &p.ids {
        let old = doc
            .annotation(id)
            .ok_or_else(|| Error::not_found(format!("no annotation {id}")))?;
        let kind = old.shape.kind();
        let mut shape = shape_object(&old.shape)?;
        if let Some(geometry) = &p.geometry {
            merge_geometry(kind, &mut shape, geometry)?;
        }
        if let Some(patch) = &p.style {
            let base = shape.get("style").cloned().unwrap_or(Value::Null);
            shape.insert("style".into(), merge_style(kind, &base, patch));
        }
        if let Some(text) = &p.text {
            if kind != AnnotationKind::Text {
                return Err(Error::bad_params(format!(
                    "annotation {id} is a {}, which has no text",
                    kind_name(kind)
                )));
            }
            shape.insert("text".into(), json!(text));
        }
        let shape = to_shape(kind, shape)?;
        if shape != old.shape {
            ops.push(Op::Update {
                annotation: Annotation { id, shape },
            });
        }
    }
    if !ops.is_empty() {
        snap::apply(session, Op::Batch(ops))?;
    }
    Ok(session.snap().to_json())
}

/// A shape's style, as JSON.
fn style_of(shape: &Shape) -> Value {
    shape_object(shape)
        .ok()
        .and_then(|mut m| m.remove("style"))
        .unwrap_or(Value::Null)
}

fn move_by(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: MoveParams = parse(params)?;
    check_ids(&p.ids)?;
    if p.dx != 0.0 || p.dy != 0.0 {
        snap::apply(
            session,
            Op::Move {
                ids: p.ids,
                dx: p.dx,
                dy: p.dy,
            },
        )?;
    } else if let Some(doc) = session.snap().document() {
        // A zero move changes nothing but still refuses ids that are not there.
        if let Some(id) = p.ids.iter().find(|&&id| doc.annotation(id).is_none()) {
            return Err(Error::not_found(format!("no annotation {id}")));
        }
    }
    Ok(session.snap().to_json())
}

fn delete(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: IdsParams = parse(params)?;
    check_ids(&p.ids)?;
    snap::apply(session, Op::Delete { ids: p.ids })?;
    let left = session.snap().selection();
    session.snap_mut().set_selection(left);
    Ok(session.snap().to_json())
}

fn reorder(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ReorderParams = parse(params)?;
    check_ids(&p.ids)?;
    let op = Op::Reorder {
        ids: p.ids,
        to: p.to.into(),
    };
    // Try it on a copy first (cheap: the image is shared), so a reorder that changes nothing
    // records no step and leaves the document clean.
    let doc = session
        .snap()
        .document()
        .ok_or_else(|| Error::new(shade_core::ErrorCode::Disabled, "No image is open"))?;
    let order = |d: &shade_doc::Document| d.annotations().iter().map(|a| a.id).collect::<Vec<_>>();
    let mut probe = doc.clone();
    probe.apply(op.clone())?;
    if order(&probe) != order(doc) {
        snap::apply(session, op)?;
    }
    Ok(session.snap().to_json())
}

fn select(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: SelectParams = parse(params)?;
    if !p.ids.is_empty() {
        check_ids(&p.ids)?;
    }
    if let Some(doc) = session.snap().document()
        && let Some(id) = p.ids.iter().find(|&&id| doc.annotation(id).is_none())
    {
        return Err(Error::not_found(format!("no annotation {id}")));
    }
    session.snap_mut().set_selection(p.ids);
    Ok(json!({ "selection": session.snap().selection() }))
}

fn has_annotations(session: &Session, params: &Value) -> Result<(), Disabled> {
    needs_document(session, params)?;
    match session.snap().document() {
        Some(d) if !d.annotations().is_empty() => Ok(()),
        _ => Err(Disabled::new("There are no annotations")),
    }
}

fn clear(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    snap::apply(session, Op::Clear)?;
    session.snap_mut().set_selection(Vec::new());
    Ok(session.snap().to_json())
}

/// The annotation kind a tool draws, if it draws one.
fn drawn_by(tool: &str) -> Option<AnnotationKind> {
    serde_json::from_value(json!(tool)).ok()
}

fn tool_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ToolParams = parse(params)?;
    if !SNAP_TOOLS.contains(&p.tool.as_str()) {
        return Err(Error::bad_params(format!(
            "`tool` is one of {}",
            SNAP_TOOLS.join(", ")
        )));
    }
    let previous = session.settings_mut().set("snap.tool", &json!(p.tool))?;
    // A drawing tool starts fresh: what was selected stays put.
    if p.tool != "select" {
        session.snap_mut().set_selection(Vec::new());
    }
    let style = match drawn_by(&p.tool) {
        Some(kind) => tool_style(session, kind)?,
        None => Value::Null,
    };
    Ok(json!({ "tool": p.tool, "previous": previous, "style": style }))
}

fn tool_style_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ToolStyleParams = parse(params)?;
    let key = settings::style_key_of(p.tool);
    let base = tool_style(session, p.tool)?;
    let style = merge_style(p.tool, &base, &p.style);
    let previous = session.settings_mut().set(key, &style)?;
    let style = tool_style(session, p.tool)?;
    Ok(json!({ "tool": p.tool, "style": style, "previous": previous }))
}

/// The tool styles `snap.tool.style.save` would write: for each kind in the selection, the
/// style of its first selected annotation (bottom to top), when that differs from its tool's.
fn new_defaults(session: &Session) -> Vec<(AnnotationKind, Value)> {
    let Some(doc) = session.snap().document() else {
        return Vec::new();
    };
    let selected = session.snap().selection();
    let mut out: Vec<(AnnotationKind, Value)> = Vec::new();
    let mut seen = HashSet::new();
    for a in doc.annotations().iter().filter(|a| selected.contains(&a.id)) {
        let kind = a.shape.kind();
        if !seen.insert(kind) {
            continue;
        }
        let style = style_of(&a.shape);
        // Both in canonical form, so a stored `4` and a drawn `4.0` compare equal.
        let canon = |v: &Value| settings::check_style(kind, v).ok();
        let current = tool_style(session, kind).ok();
        if current.as_ref().and_then(canon).is_none_or(|c| Some(c) != canon(&style)) {
            out.push((kind, style));
        }
    }
    out
}

fn has_new_default(session: &Session, params: &Value) -> Result<(), Disabled> {
    needs_document(session, params)?;
    if session.snap().selection().is_empty() {
        return Err(Disabled::new("Nothing is selected"));
    }
    if new_defaults(session).is_empty() {
        return Err(Disabled::new("The selection already has its tool's style"));
    }
    Ok(())
}

/// `snap.tool.style.save`: makes the selection's style its tools' default, one tool per kind.
fn tool_style_save(session: &mut Session, _: &Value) -> Result<Value, CmdError> {
    let defaults = new_defaults(session);
    let values: Vec<(&str, Value)> = defaults
        .iter()
        .map(|(kind, style)| (settings::style_key_of(*kind), style.clone()))
        .collect();
    session.settings_mut().set_many(&values)?;
    let mut saved = Map::new();
    for (kind, _) in &defaults {
        saved.insert(kind_name(*kind), tool_style(session, *kind)?);
    }
    Ok(json!({ "saved": saved }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_stroke_keys_go_into_its_line() {
        let base = settings::default_style(AnnotationKind::Arrow);
        let patch = json!({"color": "#00FF00", "heads": "both", "line": {"width": 9.0}});
        let Value::Object(patch) = patch else {
            unreachable!()
        };
        let out = merge_style(AnnotationKind::Arrow, &base, &patch);
        assert_eq!(out["line"]["color"], json!({"r": 0.0, "g": 1.0, "b": 0.0, "a": 1.0}));
        assert_eq!(out["line"]["width"], 9.0);
        assert_eq!(out["heads"], "both");
        assert!(out.get("color").is_none());
        assert!(settings::check_style(AnnotationKind::Arrow, &out).is_ok());
    }

    #[test]
    fn every_kind_names_its_geometry_and_drawing_tools_map_to_kinds() {
        for kind in AnnotationKind::ALL {
            assert!(!geometry_keys(kind).is_empty());
            assert_eq!(drawn_by(&kind_name(kind)), Some(kind));
            assert!(SNAP_TOOLS.contains(&kind_name(kind).as_str()));
        }
        assert_eq!(drawn_by("select"), None);
        assert_eq!(drawn_by("crop"), None);
    }
}
