//! The `palette` area: the palette library (docs/commands.md, palette).
//!
//! The library lives in the config file through [`crate::palettes`]. Every edit is a list of
//! store ops written in one config write and recorded on the Palette undo stack, so
//! `palette.undo` puts it back; `palette.delete` is Destructive (needs `confirm`) and still
//! undoable. `palette.export` writes a file and is not an undo step; replacing a file that
//! exists needs `confirm`. Commands that take `palette?` use the active palette without it.

use std::path::Path;

use anchan_color::palette::{self as formats, MAX_BYTES};
use anchan_color::{Palette, PaletteEntry, PaletteFormat, parse};
use anchan_core::{Color, Error, ErrorCode, PaletteId};
use anchan_fs::Version;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::history;
use crate::palettes::{
    self, MAX_PALETTE_COLORS, Op, Store, StoredPalette, clean_name, default_color_name,
};
use crate::session::Session;
use crate::spec::{
    CmdError, CommandSpec, Disabled, Effect, History, NoParams, parse as parse_params,
};

const P: History = History::Palette;

pub(crate) static COMMANDS: &[CommandSpec] = &[
    CommandSpec::new::<ListParams>("palette.list", "List palettes", Effect::Query, list),
    CommandSpec::new::<NameParams>("palette.get", "Get palette", Effect::Query, get),
    CommandSpec::new::<CreateParams>("palette.create", "New palette", Effect::Write, create)
        .with_history(P),
    CommandSpec::new::<RenameParams>("palette.rename", "Rename palette", Effect::Write, rename)
        .with_history(P),
    CommandSpec::new::<DeleteParams>(
        "palette.delete",
        "Delete palette",
        Effect::Destructive,
        delete,
    )
    .with_history(P),
    CommandSpec::new::<NameParams>(
        "palette.activate",
        "Set active palette",
        Effect::Write,
        activate,
    )
    .with_history(P),
    CommandSpec::new::<ColorAddParams>("palette.color.add", "Add color", Effect::Write, color_add)
        .with_history(P),
    CommandSpec::new::<IndexParams>(
        "palette.color.remove",
        "Remove color",
        Effect::Write,
        color_remove,
    )
    .with_history(P),
    CommandSpec::new::<ColorRenameParams>(
        "palette.color.rename",
        "Rename color",
        Effect::Write,
        color_rename,
    )
    .with_history(P),
    CommandSpec::new::<ColorSetParams>(
        "palette.color.set",
        "Change color",
        Effect::Write,
        color_set,
    )
    .with_history(P),
    CommandSpec::new::<ColorMoveParams>(
        "palette.color.move",
        "Move color",
        Effect::Write,
        color_move,
    )
    .with_history(P),
    CommandSpec::new::<MoveParams>("palette.move", "Move palette", Effect::Write, move_palette)
        .with_history(P),
    CommandSpec::new::<ImportParams>("palette.import", "Import", Effect::Write, import)
        .with_history(P),
    CommandSpec::new::<ExportParams>("palette.export", "Export", Effect::Write, export),
    CommandSpec::new::<NoParams>("palette.undo", "Undo", Effect::Write, undo)
        .with_enabled(can_undo),
    CommandSpec::new::<NoParams>("palette.redo", "Redo", Effect::Write, redo)
        .with_enabled(can_redo),
];

/// `palette.list`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListParams {
    /// Keeps palettes whose name, or a color's name or hex, contains this (ignoring case).
    #[serde(default)]
    query: Option<String>,
}

/// `palette.get` and `palette.activate`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NameParams {
    /// The palette's name (case does not matter).
    name: String,
}

/// A color to put in a palette: text in any format the parser reads, or that and a name.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
enum ColorSpec {
    /// Just the color; it is named after the nearest known color.
    Text(String),
    /// A color and its name.
    Named {
        /// The color, in any format the parser reads.
        color: String,
        /// The name; the nearest known color name when left out.
        #[serde(default)]
        name: Option<String>,
    },
}

/// `palette.create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CreateParams {
    /// The new palette's name, unique ignoring case.
    name: String,
    /// The colors to start with.
    #[serde(default)]
    colors: Vec<ColorSpec>,
}

/// `palette.rename`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenameParams {
    /// The palette's current name.
    name: String,
    /// The new name.
    to: String,
}

/// `palette.move`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MoveParams {
    /// The palette's name (case does not matter).
    name: String,
    /// Its new place in library order, 0 first. "Recent colors" always stays first.
    to_index: usize,
}

/// `palette.delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DeleteParams {
    /// The palette's name.
    name: String,
    /// Must be `true`.
    #[serde(default)]
    #[allow(dead_code)]
    confirm: bool,
}

/// `palette.color.add`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ColorAddParams {
    /// The palette; the active one when left out.
    #[serde(default)]
    palette: Option<String>,
    /// The color, in any format the parser reads.
    color: String,
    /// The color's name; the nearest known color name when left out.
    #[serde(default)]
    name: Option<String>,
    /// Where it goes, 0 first; the end when left out.
    #[serde(default)]
    index: Option<usize>,
}

/// `palette.color.remove`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct IndexParams {
    /// The palette; the active one when left out.
    #[serde(default)]
    palette: Option<String>,
    /// The color's position, from 0.
    index: usize,
}

/// `palette.color.rename`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ColorRenameParams {
    /// The palette; the active one when left out.
    #[serde(default)]
    palette: Option<String>,
    /// The color's position, from 0.
    index: usize,
    /// The new name.
    name: String,
}

/// `palette.color.set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ColorSetParams {
    /// The palette; the active one when left out.
    #[serde(default)]
    palette: Option<String>,
    /// The color's position, from 0.
    index: usize,
    /// The new color, in any format the parser reads.
    color: String,
    /// Drag key: edits sent with the same key in a row are one undo step.
    #[serde(default)]
    #[allow(dead_code)] // the history reads it from the raw params
    coalesce: Option<String>,
}

/// `palette.color.move`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ColorMoveParams {
    /// The palette the color is in; the active one when left out.
    #[serde(default)]
    palette: Option<String>,
    /// The color's position, from 0.
    index: usize,
    /// Where it goes in the target palette, counted after it is taken out; the end when left
    /// out.
    #[serde(default)]
    to_index: Option<usize>,
    /// The palette it moves to; the same palette when left out.
    #[serde(default)]
    to_palette: Option<String>,
}

/// `palette.import`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ImportParams {
    /// The file to read.
    path: String,
    /// The format; from the extension when left out, else guessed from the content.
    #[serde(default)]
    format: Option<PaletteFormat>,
    /// The new palette's name; the file's palette name, else the file name, when left out.
    /// A name in use gets a number.
    #[serde(default)]
    name: Option<String>,
}

/// `palette.export`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportParams {
    /// The palette's name.
    name: String,
    /// The file to write. Its folder must exist.
    path: String,
    /// The format; from the extension when left out.
    #[serde(default)]
    format: Option<PaletteFormat>,
    /// Must be `true` to replace a file that exists.
    #[serde(default)]
    confirm: bool,
}

fn read_store(session: &Session) -> (Store, Vec<String>) {
    Store::read(session.config())
}

fn parse_color(text: &str) -> Result<Color, CmdError> {
    Ok(parse(text)?.color)
}

fn entry_for(color: Color, name: Option<&str>) -> Result<PaletteEntry, CmdError> {
    let name = match name {
        Some(n) => clean_name(n, "color")?,
        None => default_color_name(color),
    };
    Ok(PaletteEntry::new(name, color))
}

fn check_index(p: &StoredPalette, index: usize) -> Result<PaletteEntry, CmdError> {
    p.palette.colors.get(index).cloned().ok_or_else(|| {
        Error::bad_params(format!(
            "\"{}\" has {} colors; there is no index {index}",
            p.palette.name,
            p.palette.colors.len()
        ))
    })
}

/// The palette `id` as results show it, after an edit.
fn palette_json(store: &Store, id: PaletteId) -> Value {
    store
        .get(id)
        .map_or(Value::Null, |p| p.to_json(store.active()))
}

/// `{ active, palettes: [{ id, name, active, auto, count, colors: [hex] }] }`, plus
/// `problem` when some palettes cannot be read.
fn list(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let ListParams { query } = parse_params(params)?;
    let (store, problems) = read_store(session);
    let query = query
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());
    let palettes: Vec<Value> = store
        .items()
        .iter()
        .filter(|p| query.as_deref().is_none_or(|q| matches(p, q)))
        .map(|p| p.summary(store.active()))
        .collect();
    let mut out = json!({ "active": store.active(), "palettes": palettes });
    if let (Some(first), Some(map)) = (problems.first(), out.as_object_mut()) {
        map.insert("problem".into(), json!(first));
    }
    Ok(out)
}

fn matches(p: &StoredPalette, q: &str) -> bool {
    p.palette.name.to_lowercase().contains(q)
        || p.palette.colors.iter().any(|e| {
            e.name.to_lowercase().contains(q)
                || crate::pick::color_json(e.color)["hex"]
                    .as_str()
                    .is_some_and(|h| h.to_lowercase().contains(q))
        })
}

/// The palette: `{ id, name, active, auto, colors: [{ index, name, color }] }`.
fn get(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NameParams { name } = parse_params(params)?;
    let (store, _) = read_store(session);
    Ok(store.named(&name)?.to_json(store.active()))
}

/// Inserts a new palette and makes it active when none is. Returns the ops.
fn insert_new(store: &mut Store, palette: Palette) -> Result<(Vec<Op>, PaletteId), CmdError> {
    let p = store.new_palette(palette)?;
    let id = p.id;
    let mut ops = vec![Op::Insert {
        at: store.items().len(),
        palette: p,
    }];
    if store.active().is_none() {
        ops.push(Op::Activate {
            from: None,
            to: Some(id),
        });
    }
    store.apply_all(&ops)?;
    Ok((ops, id))
}

/// The new palette. It becomes active when no palette is.
fn create(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: CreateParams = parse_params(params)?;
    if p.colors.len() > MAX_PALETTE_COLORS {
        return Err(Error::bad_params(format!(
            "a palette holds at most {MAX_PALETTE_COLORS} colors"
        )));
    }
    let colors = p
        .colors
        .iter()
        .map(|c| match c {
            ColorSpec::Text(text) => entry_for(parse_color(text)?, None),
            ColorSpec::Named { color, name } => entry_for(parse_color(color)?, name.as_deref()),
        })
        .collect::<Result<Vec<_>, CmdError>>()?;
    palettes::edit(session, |store| {
        let name = store.check_name(&p.name, None)?;
        let (ops, id) = insert_new(store, Palette::new(name, colors))?;
        Ok((ops, palette_json(store, id)))
    })
}

/// The renamed palette. "Recent colors" cannot be renamed.
fn rename(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let RenameParams { name, to } = parse_params(params)?;
    palettes::edit(session, |store| {
        let p = store.named(&name)?;
        let id = p.id;
        if p.auto.is_some() {
            return Err(Error::bad_params(format!(
                "\"{}\" fills itself and cannot be renamed",
                p.palette.name
            )));
        }
        let from = p.palette.name.clone();
        let to = store.check_name(&to, Some(id))?;
        let ops = if to == from {
            Vec::new()
        } else {
            vec![Op::Rename { id, from, to }]
        };
        store.apply_all(&ops)?;
        Ok((ops, palette_json(store, id)))
    })
}

/// `{ deleted: { id, name }, active }`. Deleting the active palette makes its neighbour
/// active (the next one, else the one before).
fn delete(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let DeleteParams { name, .. } = parse_params(params)?;
    palettes::edit(session, |store| {
        let p = store.named(&name)?.clone();
        if p.auto.is_some() {
            return Err(Error::bad_params(format!(
                "\"{}\" fills itself and cannot be deleted; remove its colors instead",
                p.palette.name
            )));
        }
        let at = store
            .items()
            .iter()
            .position(|x| x.id == p.id)
            .unwrap_or_default();
        let mut ops = Vec::new();
        if store.active() == Some(p.id) {
            let items = store.items();
            let next = items
                .get(at + 1)
                .or_else(|| at.checked_sub(1).and_then(|i| items.get(i)))
                .map(|x| x.id);
            ops.push(Op::Activate {
                from: Some(p.id),
                to: next,
            });
        }
        let deleted = json!({ "id": p.id, "name": p.palette.name });
        ops.push(Op::Remove { at, palette: p });
        store.apply_all(&ops)?;
        Ok((ops, json!({ "deleted": deleted, "active": store.active() })))
    })
}

/// `bad_params` for "Recent colors" (or any palette that fills itself): only its colors can
/// be removed, or moved out to another palette.
fn editable(p: &StoredPalette, what: &str) -> Result<(), Error> {
    if p.auto.is_some() {
        return Err(Error::bad_params(format!(
            "\"{}\" fills itself and cannot {what}; remove its colors or move them out instead",
            p.palette.name
        )));
    }
    Ok(())
}

/// The palette, now active. "Recent colors" cannot be.
fn activate(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let NameParams { name } = parse_params(params)?;
    palettes::edit(session, |store| {
        let p = store.named(&name)?;
        editable(p, "be the active palette")?;
        let id = p.id;
        let ops = if store.active() == Some(id) {
            Vec::new()
        } else {
            vec![Op::Activate {
                from: store.active(),
                to: Some(id),
            }]
        };
        store.apply_all(&ops)?;
        Ok((ops, palette_json(store, id)))
    })
}

/// `{ palette, index }`: the palette after the edit and the color's position.
fn color_result(store: &Store, id: PaletteId, index: usize) -> Value {
    json!({ "palette": palette_json(store, id), "index": index })
}

fn color_add(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ColorAddParams = parse_params(params)?;
    let entry = entry_for(parse_color(&p.color)?, p.name.as_deref())?;
    palettes::edit(session, |store| {
        let target = store.named_or_active(p.palette.as_deref())?;
        editable(target, "take colors")?;
        let len = target.palette.colors.len();
        let at = p.index.unwrap_or(len);
        if at > len {
            return Err(Error::bad_params(format!(
                "index {at} is past the end ({len})"
            )));
        }
        let id = target.id;
        let ops = vec![Op::ColorInsert { id, at, entry }];
        store.apply_all(&ops)?;
        Ok((ops, color_result(store, id, at)))
    })
}

fn color_remove(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: IndexParams = parse_params(params)?;
    palettes::edit(session, |store| {
        let target = store.named_or_active(p.palette.as_deref())?;
        let entry = check_index(target, p.index)?;
        let id = target.id;
        let ops = vec![Op::ColorRemove {
            id,
            at: p.index,
            entry,
        }];
        store.apply_all(&ops)?;
        Ok((ops, color_result(store, id, p.index)))
    })
}

fn set_op(id: PaletteId, at: usize, from: PaletteEntry, to: PaletteEntry) -> Vec<Op> {
    if from == to {
        Vec::new()
    } else {
        vec![Op::ColorSet { id, at, from, to }]
    }
}

fn color_rename(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ColorRenameParams = parse_params(params)?;
    let name = clean_name(&p.name, "color")?;
    palettes::edit(session, |store| {
        let target = store.named_or_active(p.palette.as_deref())?;
        editable(target, "have its colors renamed")?;
        let from = check_index(target, p.index)?;
        let id = target.id;
        let mut to = from.clone();
        to.name = name;
        let ops = set_op(id, p.index, from, to);
        store.apply_all(&ops)?;
        Ok((ops, color_result(store, id, p.index)))
    })
}

/// Changes a color and keeps its name, unless the name was the old color's default name: then
/// it follows the new color.
fn color_set(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ColorSetParams = parse_params(params)?;
    let color = parse_color(&p.color)?;
    palettes::edit(session, |store| {
        let target = store.named_or_active(p.palette.as_deref())?;
        editable(target, "have its colors changed")?;
        let from = check_index(target, p.index)?;
        let id = target.id;
        let mut to = from.clone();
        if from.name == default_color_name(from.color) {
            to.name = default_color_name(color);
        }
        to.color = color;
        let ops = set_op(id, p.index, from, to);
        store.apply_all(&ops)?;
        Ok((ops, color_result(store, id, p.index)))
    })
}

/// `{ palette, index }` for the palette the color is now in, plus `from` (the source palette)
/// when it moved between palettes.
fn color_move(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ColorMoveParams = parse_params(params)?;
    palettes::edit(session, |store| {
        let source = store.named_or_active(p.palette.as_deref())?;
        let entry = check_index(source, p.index)?;
        let from_id = source.id;
        let target = match &p.to_palette {
            Some(name) => store.named(name)?,
            None => source,
        };
        editable(target, "take colors or be reordered")?;
        let to_id = target.id;
        let room = if to_id == from_id {
            target.palette.colors.len().saturating_sub(1)
        } else {
            target.palette.colors.len()
        };
        let to_index = p.to_index.unwrap_or(room);
        if to_index > room {
            return Err(Error::bad_params(format!(
                "to_index {to_index} is past the end ({room})"
            )));
        }
        if to_id != from_id && room >= MAX_PALETTE_COLORS {
            return Err(Error::bad_params(format!(
                "a palette holds at most {MAX_PALETTE_COLORS} colors"
            )));
        }
        let ops = if to_id == from_id && to_index == p.index {
            Vec::new()
        } else {
            vec![
                Op::ColorRemove {
                    id: from_id,
                    at: p.index,
                    entry: entry.clone(),
                },
                Op::ColorInsert {
                    id: to_id,
                    at: to_index,
                    entry,
                },
            ]
        };
        store.apply_all(&ops)?;
        let mut out = color_result(store, to_id, to_index);
        if to_id != from_id
            && let Some(map) = out.as_object_mut()
        {
            map.insert("from".into(), palette_json(store, from_id));
        }
        Ok((ops, out))
    })
}

/// The palette at its new place in library order: `{ palette, index }`. "Recent colors" stays
/// first: it cannot move, and nothing moves above it.
fn move_palette(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: MoveParams = parse_params(params)?;
    palettes::edit(session, |store| {
        let palette = store.named(&p.name)?.clone();
        editable(&palette, "move")?;
        let first = usize::from(store.recent().is_some());
        let last = store.items().len().saturating_sub(1);
        if p.to_index < first || p.to_index > last {
            return Err(Error::bad_params(format!(
                "to_index must be from {first} to {last}"
            )));
        }
        let at = store
            .items()
            .iter()
            .position(|x| x.id == palette.id)
            .unwrap_or_default();
        let id = palette.id;
        let ops = if at == p.to_index {
            Vec::new()
        } else {
            vec![
                Op::Remove {
                    at,
                    palette: palette.clone(),
                },
                Op::Insert {
                    at: p.to_index,
                    palette,
                },
            ]
        };
        store.apply_all(&ops)?;
        Ok((
            ops,
            json!({ "palette": palette_json(store, id), "index": p.to_index }),
        ))
    })
}

fn file_format(path: &Path) -> Option<PaletteFormat> {
    path.extension()
        .and_then(|e| e.to_str())
        .and_then(PaletteFormat::from_extension)
}

/// The new palette, with `format` (the one read). Colors without a name get the nearest
/// known color name. It becomes active when no palette is.
fn import(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ImportParams = parse_params(params)?;
    let path = Path::new(&p.path);
    let bytes = anchan_fs::read_limited(path, MAX_BYTES as u64)?.bytes;
    let format = p
        .format
        .or_else(|| file_format(path))
        .unwrap_or_else(|| PaletteFormat::sniff(&bytes));
    let mut palette = formats::read(format, &bytes)?;
    for entry in &mut palette.colors {
        if entry.name.trim().is_empty() {
            entry.name = default_color_name(entry.color);
        }
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    palettes::edit(session, |store| {
        palette.name = match &p.name {
            Some(name) => store.check_name(name, None)?,
            None => {
                let base = if palette.name.trim().is_empty() {
                    &stem
                } else {
                    &palette.name
                };
                let cleaned: String = base
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                store.free_name(&cleaned)
            }
        };
        let (ops, id) = insert_new(store, palette)?;
        let mut out = palette_json(store, id);
        if let Some(map) = out.as_object_mut() {
            map.insert("format".into(), json!(format));
        }
        Ok((ops, out))
    })
}

/// `{ path, format, colors, bytes }`. The bytes are the same for the same palette every time.
fn export(session: &mut Session, params: &Value) -> Result<Value, CmdError> {
    let p: ExportParams = parse_params(params)?;
    let path = Path::new(&p.path);
    let format = p.format.or_else(|| file_format(path)).ok_or_else(|| {
        Error::bad_params(format!(
            "cannot tell the format from \"{}\"; pass `format`",
            p.path
        ))
    })?;
    let (store, _) = read_store(session);
    let palette = store.named(&p.name)?;
    let bytes = formats::write(format, &palette.palette)?;
    let version = anchan_fs::version(path)?;
    if version != Version::Absent && !p.confirm {
        return Err(Error::new(
            ErrorCode::NeedsConfirm,
            format!(
                "{} exists; pass \"confirm\": true to replace it",
                path.display()
            ),
        ));
    }
    anchan_fs::write(path, &bytes, &version)?;
    Ok(json!({
        "path": p.path,
        "format": format,
        "colors": palette.palette.colors.len(),
        "bytes": bytes.len(),
    }))
}

const TARGET: History = History::Palette;

history::undo_redo_commands!(TARGET);

#[cfg(test)]
mod tests {
    use super::*;
    use anchan_core::ErrorCode;

    #[test]
    fn undo_and_redo_are_disabled_with_empty_history() {
        let mut s = Session::new().unwrap();
        for id in ["palette.undo", "palette.redo"] {
            let err = s.execute(id, json!({})).unwrap_err();
            assert_eq!(err.code, ErrorCode::Disabled, "{id}");
        }
    }
}
