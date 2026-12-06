//! The palette store (docs/architecture.md §7): the palette library, the active palette and
//! the automatic "Recent colors" palette, kept in the `palettes` section of the config file.
//!
//! ```json
//! "palettes": {
//!   "active": 1,
//!   "next_id": 3,
//!   "items": [
//!     { "id": 1, "name": "Brand", "colors": [{ "name": "Blue", "color": { "r": 0.2, ... } }] },
//!     { "id": 2, "name": "Recent colors", "auto": "recent", "colors": [...] }
//!   ]
//! }
//! ```
//!
//! - Each palette has a [`PaletteId`] that is never reused: `next_id` only grows, and undoing
//!   a create does not give its id back.
//! - Palettes are addressed by name in commands. Names are unique ignoring case, trimmed, not
//!   empty, at most [`MAX_NAME_CHARS`] characters and free of control characters.
//! - Keys Anchan does not know, in the section, a palette or a color, are kept.
//! - The `palette.*` commands in `cmd/palette.rs` are the only writers. Each edit is a list of
//!   [`Op`]s applied in one config write and recorded as one [`PaletteChange`] on the Palette
//!   undo stack. Ops find palettes by id and colors by index and value, so undo still works
//!   after "Recent colors" gains a color.
//! - A palette item Anchan cannot read is reported as a `problem` and skipped by reads; while
//!   one is there, edits fail with `io` and the section is never overwritten.

use std::time::{SystemTime, UNIX_EPOCH};

use anchan_color::palette::{MAX_COLORS, MAX_NAME_CHARS};
use anchan_color::{Palette, PaletteEntry, names};
use anchan_core::{Color, Error, ErrorCode, PaletteId, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::config::Config;
use crate::history::Change;
use crate::pick::color_json;
use crate::session::Session;
use crate::spec::CmdError;

/// The config section the store owns.
pub const SECTION: &str = "palettes";

/// The name of the automatic palette of recent picks. User palettes cannot take it.
pub const RECENT: &str = "Recent colors";

/// The most colors "Recent colors" keeps; the oldest go first.
pub const RECENT_MAX: usize = 100;

/// The color field that stamps a pick in "Recent colors", in Unix seconds.
pub const PICKED_AT: &str = "picked_at";

/// What fills an automatic palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Auto {
    /// "Recent colors": the eyedropper's recent picks.
    /// Stored as `recent`; config files written before it was renamed say `picked_today`.
    #[serde(alias = "picked_today")]
    Recent,
}

/// One palette in the store: its id, whether it fills itself, and the palette data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredPalette {
    /// The palette's id, unique in the store.
    pub id: PaletteId,
    /// Set on an automatic palette.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<Auto>,
    /// The name, colors and unknown fields.
    #[serde(flatten)]
    pub palette: Palette,
}

impl StoredPalette {
    /// The palette as command results show it: `{ id, name, active, auto, colors }`, each
    /// color `{ index, name, color }`.
    pub fn to_json(&self, active: Option<PaletteId>) -> Value {
        let colors: Vec<Value> = self
            .palette
            .colors
            .iter()
            .enumerate()
            .map(|(index, e)| json!({ "index": index, "name": e.name, "color": color_json(e.color) }))
            .collect();
        json!({
            "id": self.id,
            "name": self.palette.name,
            "active": active == Some(self.id),
            "auto": self.auto,
            "colors": colors,
        })
    }

    /// A short form for lists: `{ id, name, active, auto, count, colors: [hex] }`.
    pub fn summary(&self, active: Option<PaletteId>) -> Value {
        let colors: Vec<Value> = self
            .palette
            .colors
            .iter()
            .map(|e| color_json(e.color)["hex"].clone())
            .collect();
        json!({
            "id": self.id,
            "name": self.palette.name,
            "active": active == Some(self.id),
            "auto": self.auto,
            "count": self.palette.colors.len(),
            "colors": colors,
        })
    }
}

/// The whole palette library, as read from the `palettes` section.
#[derive(Debug, Clone, PartialEq)]
pub struct Store {
    active: Option<PaletteId>,
    next_id: PaletteId,
    items: Vec<StoredPalette>,
}

impl Default for Store {
    fn default() -> Self {
        Store {
            active: None,
            next_id: PaletteId::FIRST,
            items: Vec::new(),
        }
    }
}

impl Store {
    /// The store in `config`, skipping items it cannot read. The strings say what was
    /// skipped and why.
    pub fn read(config: &Config) -> (Store, Vec<String>) {
        match config.section(SECTION) {
            None => (Store::default(), Vec::new()),
            Some(Value::Object(map)) => Store::parse(map),
            Some(_) => (
                Store::default(),
                vec![format!("the `{SECTION}` section is not an object")],
            ),
        }
    }

    /// Parses a section, keeping every item it can read.
    fn parse(map: &Map<String, Value>) -> (Store, Vec<String>) {
        let mut problems = Vec::new();
        let mut store = Store::default();
        if let Some(v) = map.get("next_id") {
            match v.as_u64().map(PaletteId::new) {
                Some(Ok(id)) => store.next_id = id.max(PaletteId::FIRST),
                _ => problems.push(format!("`next_id` {v} is not a palette id")),
            }
        }
        match map.get("items") {
            None => {}
            Some(Value::Array(items)) => {
                for (n, item) in items.iter().enumerate() {
                    match StoredPalette::deserialize(item) {
                        Ok(p) if store.get(p.id).is_some() => {
                            problems.push(format!("palette {n} repeats id {}", p.id));
                        }
                        Ok(p) => store.items.push(p),
                        Err(e) => problems.push(format!("palette {n} cannot be read: {e}")),
                    }
                }
            }
            Some(_) => problems.push("`items` is not a list".into()),
        }
        store.active = map
            .get("active")
            .and_then(Value::as_u64)
            .and_then(|v| PaletteId::new(v).ok())
            .filter(|id| store.get(*id).is_some());
        store.settle();
        (store, problems)
    }

    /// Parses a section for an edit: any problem fails, so nothing Anchan cannot read is lost.
    fn parse_strict(map: &Map<String, Value>) -> Result<Store> {
        let (store, problems) = Store::parse(map);
        match problems.first() {
            None => Ok(store),
            Some(first) => Err(Error::new(
                ErrorCode::Io,
                format!(
                    "the palettes in the config file have a problem ({first}); fix it, Anchan \
                     will not overwrite them"
                ),
            )),
        }
    }

    /// Writes the store into the section, leaving keys it does not own alone.
    /// Nothing is changed when it fails.
    fn write_into(&self, map: &mut Map<String, Value>) -> Result<()> {
        let items = serde_json::to_value(&self.items)
            .map_err(|e| Error::internal(format!("cannot write the palettes: {e}")))?;
        check_size(&items)?;
        match self.active {
            Some(id) => {
                map.insert("active".into(), json!(id));
            }
            None => {
                map.shift_remove("active");
            }
        }
        map.insert("next_id".into(), json!(self.next_id));
        map.insert("items".into(), items);
        Ok(())
    }

    /// Keeps `next_id` above every id, `active` pointing at a palette that is not automatic,
    /// and "Recent colors" first, under its own name.
    fn settle(&mut self) {
        if let Some(at) = self.items.iter().position(|p| p.auto == Some(Auto::Recent)) {
            let recent = self.items.remove(at);
            self.items.insert(0, recent);
            self.items[0].palette.name = RECENT.to_owned();
        }
        if self
            .active
            .is_some_and(|id| self.get(id).is_some_and(|p| p.auto.is_some()))
        {
            self.active = self.items.iter().find(|p| p.auto.is_none()).map(|p| p.id);
        }
        if let Some(max) = self.items.iter().map(|p| p.id).max()
            && let Some(next) = max.next()
            && next > self.next_id
        {
            self.next_id = next;
        }
        if self.active.is_some_and(|id| self.get(id).is_none()) {
            self.active = None;
        }
    }

    /// Every palette, in library order.
    pub fn items(&self) -> &[StoredPalette] {
        &self.items
    }

    /// The active palette's id.
    pub fn active(&self) -> Option<PaletteId> {
        self.active
    }

    /// The palette with this id.
    pub fn get(&self, id: PaletteId) -> Option<&StoredPalette> {
        self.items.iter().find(|p| p.id == id)
    }

    fn get_mut(&mut self, id: PaletteId) -> Result<&mut StoredPalette> {
        self.items
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| Error::not_found(format!("palette {id} is gone")))
    }

    fn position(&self, id: PaletteId) -> Option<usize> {
        self.items.iter().position(|p| p.id == id)
    }

    /// The palette named `name`: an exact match, else one that matches ignoring case.
    pub fn find(&self, name: &str) -> Option<&StoredPalette> {
        let name = name.trim();
        self.items
            .iter()
            .find(|p| p.palette.name == name)
            .or_else(|| self.items.iter().find(|p| same_name(&p.palette.name, name)))
    }

    /// The palette named `name`, or `not_found`.
    pub fn named(&self, name: &str) -> Result<&StoredPalette> {
        self.find(name)
            .ok_or_else(|| Error::not_found(format!("no palette named \"{}\"", name.trim())))
    }

    /// The palette named `name`, or the active one when `name` is `None`.
    pub fn named_or_active(&self, name: Option<&str>) -> Result<&StoredPalette> {
        match name {
            Some(name) => self.named(name),
            None => self.active.and_then(|id| self.get(id)).ok_or_else(|| {
                Error::not_found("there is no active palette; pass `palette` to choose one")
            }),
        }
    }

    /// The automatic "Recent colors" palette, once a pick has made it.
    pub fn recent(&self) -> Option<&StoredPalette> {
        self.items.iter().find(|p| p.auto == Some(Auto::Recent))
    }

    /// Hands out the next id.
    fn take_id(&mut self) -> Result<PaletteId> {
        let id = self.next_id;
        self.next_id = id
            .next()
            .ok_or_else(|| Error::new(ErrorCode::Io, "out of palette ids"))?;
        Ok(id)
    }

    /// A new palette with the next id, at the end of the library. Does not insert it.
    /// Fields the store owns are dropped from the palette's unknown fields (an Anchan JSON
    /// import may carry them), so they cannot override the new id or make it automatic.
    pub(crate) fn new_palette(&mut self, mut palette: Palette) -> Result<StoredPalette> {
        for key in ["id", "auto"] {
            palette.extra.shift_remove(key);
        }
        Ok(StoredPalette {
            id: self.take_id()?,
            auto: None,
            palette,
        })
    }

    /// Checks `name` for a palette (other than `except`) and returns it trimmed.
    pub(crate) fn check_name(&self, name: &str, except: Option<PaletteId>) -> Result<String> {
        let name = clean_name(name, "palette")?;
        if same_name(&name, RECENT) {
            return Err(Error::bad_params(format!(
                "\"{RECENT}\" is the automatic palette's name; choose another"
            )));
        }
        if let Some(other) = self.find(&name).filter(|p| Some(p.id) != except) {
            return Err(Error::bad_params(format!(
                "a palette named \"{}\" already exists",
                other.palette.name
            )));
        }
        Ok(name)
    }

    /// `base`, or `base 2`, `base 3`... the first free palette name.
    pub(crate) fn free_name(&self, base: &str) -> String {
        let base = base.trim();
        let base = if base.is_empty() || same_name(base, RECENT) {
            if base.is_empty() { "Palette" } else { "Picked" }
        } else {
            base
        };
        let clip = |max: usize| -> String {
            base.chars()
                .take(max)
                .collect::<String>()
                .trim_end()
                .to_owned()
        };
        let whole = clip(MAX_NAME_CHARS);
        if self.find(&whole).is_none() {
            return whole;
        }
        // Room for a ` <n>` suffix.
        let short = clip(MAX_NAME_CHARS - 8);
        (2u64..)
            .map(|n| format!("{short} {n}"))
            .find(|name| self.find(name).is_none())
            .unwrap_or(whole)
    }

    /// Applies ops in order. Stops at the first that fails; the caller drops the store then.
    pub(crate) fn apply_all(&mut self, ops: &[Op]) -> Result<()> {
        for op in ops {
            op.apply(self)?;
        }
        Ok(())
    }
}

/// The most bytes the palettes may take in the config file: three quarters of what Anchan
/// reads, leaving room for settings. Past it, a saved file would no longer open.
pub const MAX_SECTION_BYTES: u64 = crate::config::MAX_FILE_BYTES / 4 * 3;

/// Fails when `items`, written pretty inside the config file, would pass
/// [`MAX_SECTION_BYTES`].
fn check_size(items: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(items)
        .map_err(|e| Error::internal(format!("cannot write the palettes: {e}")))?;
    // In the file each line sits four spaces deeper (root, then `palettes`).
    let lines = text.bytes().filter(|b| *b == b'\n').count() + 1;
    let size = (text.len() + 4 * lines) as u64;
    if size > MAX_SECTION_BYTES {
        return Err(Error::bad_params(format!(
            "the palettes would take {size} bytes, over the {MAX_SECTION_BYTES} the config file \
             holds for them; remove some colors or palettes first"
        )));
    }
    Ok(())
}

/// Whether two names are the same, ignoring case.
pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// Checks a palette or color name and returns it trimmed.
pub(crate) fn clean_name(name: &str, what: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::bad_params(format!("a {what} name cannot be empty")));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(Error::bad_params(format!(
            "a {what} name can be at most {MAX_NAME_CHARS} characters"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(Error::bad_params(format!(
            "a {what} name cannot hold control characters"
        )));
    }
    Ok(name.to_owned())
}

/// The name a new color gets when none is given: the nearest known color name.
pub fn default_color_name(color: Color) -> String {
    names::nearest(color).map_or_else(|| "Color".to_owned(), |n| n.name.to_owned())
}

/// The most colors a palette may hold.
pub const MAX_PALETTE_COLORS: usize = MAX_COLORS;

/// One reversible edit of the store.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Op {
    /// Puts a palette into the library at `at` (clamped).
    Insert { at: usize, palette: StoredPalette },
    /// Takes a palette out of the library; `at` is where it was.
    Remove { at: usize, palette: StoredPalette },
    /// Renames a palette.
    Rename {
        id: PaletteId,
        from: String,
        to: String,
    },
    /// Changes the active palette.
    Activate {
        from: Option<PaletteId>,
        to: Option<PaletteId>,
    },
    /// Puts a color into a palette at `at`.
    ColorInsert {
        id: PaletteId,
        at: usize,
        entry: PaletteEntry,
    },
    /// Takes the color `entry` out of a palette; `at` is where it was.
    ColorRemove {
        id: PaletteId,
        at: usize,
        entry: PaletteEntry,
    },
    /// Replaces the color at `at`.
    ColorSet {
        id: PaletteId,
        at: usize,
        from: PaletteEntry,
        to: PaletteEntry,
    },
}

impl Op {
    fn inverse(&self) -> Op {
        match self.clone() {
            Op::Insert { at, palette } => Op::Remove { at, palette },
            Op::Remove { at, palette } => Op::Insert { at, palette },
            Op::Rename { id, from, to } => Op::Rename {
                id,
                from: to,
                to: from,
            },
            Op::Activate { from, to } => Op::Activate { from: to, to: from },
            Op::ColorInsert { id, at, entry } => Op::ColorRemove { id, at, entry },
            Op::ColorRemove { id, at, entry } => Op::ColorInsert { id, at, entry },
            Op::ColorSet { id, at, from, to } => Op::ColorSet {
                id,
                at,
                from: to,
                to: from,
            },
        }
    }

    fn apply(&self, store: &mut Store) -> Result<()> {
        match self {
            Op::Insert { at, palette } => {
                if store.get(palette.id).is_some() {
                    return Err(Error::internal(format!(
                        "palette {} is already there",
                        palette.id
                    )));
                }
                let at = (*at).min(store.items.len());
                store.items.insert(at, palette.clone());
            }
            Op::Remove { palette, .. } => {
                let at = store
                    .position(palette.id)
                    .ok_or_else(|| Error::not_found(format!("palette {} is gone", palette.id)))?;
                store.items.remove(at);
            }
            Op::Rename { id, to, .. } => {
                store.get_mut(*id)?.palette.name.clone_from(to);
            }
            Op::Activate { to, .. } => {
                if let Some(id) = to {
                    store.get_mut(*id)?;
                }
                store.active = *to;
            }
            Op::ColorInsert { id, at, entry } => {
                let colors = &mut store.get_mut(*id)?.palette.colors;
                if colors.len() >= MAX_PALETTE_COLORS {
                    return Err(Error::bad_params(format!(
                        "a palette holds at most {MAX_PALETTE_COLORS} colors"
                    )));
                }
                let at = (*at).min(colors.len());
                colors.insert(at, entry.clone());
            }
            Op::ColorRemove { id, at, entry } => {
                let colors = &mut store.get_mut(*id)?.palette.colors;
                let at = locate(colors, *at, entry)?;
                colors.remove(at);
            }
            Op::ColorSet { id, at, from, to } => {
                let colors = &mut store.get_mut(*id)?.palette.colors;
                let at = locate(colors, *at, from)?;
                if let Some(slot) = colors.get_mut(at) {
                    *slot = to.clone();
                }
            }
        }
        store.settle();
        Ok(())
    }
}

/// Where `entry` is: at `at` if it is there, else its first copy. Undo uses this so a color
/// that moved (a pick pruned before it) is still found.
fn locate(colors: &[PaletteEntry], at: usize, entry: &PaletteEntry) -> Result<usize> {
    if colors.get(at) == Some(entry) {
        return Ok(at);
    }
    colors
        .iter()
        .position(|e| e == entry)
        .ok_or_else(|| Error::not_found(format!("the color \"{}\" is gone", entry.name)))
}

/// Edits the store in one config write. `change` gets the store and returns the ops it made
/// (already applied) and its result; the ops are recorded on the Palette stack.
pub(crate) fn edit<T>(
    session: &mut Session,
    change: impl FnOnce(&mut Store) -> Result<(Vec<Op>, T)>,
) -> Result<T> {
    let (ops, out) = session.config_mut().edit_section(SECTION, |map| {
        let mut store = Store::parse_strict(map)?;
        let (ops, out) = change(&mut store)?;
        if !ops.is_empty() {
            store.write_into(map)?;
        }
        Ok((ops, out))
    })?;
    if !ops.is_empty() {
        session.record(Box::new(PaletteChange(ops)));
    }
    Ok(out)
}

/// Applies ops outside a command (undo and redo), in one config write.
fn replay(session: &mut Session, ops: &[Op]) -> Result<()> {
    session.config_mut().edit_section(SECTION, |map| {
        let mut store = Store::parse_strict(map)?;
        store.apply_all(ops)?;
        store.write_into(map)
    })
}

/// One command's palette edit on the undo stack: its ops, undone and redone together in one
/// config write, so a move is never left half done.
#[derive(Debug)]
pub(crate) struct PaletteChange(pub(crate) Vec<Op>);

impl Change for PaletteChange {
    fn undo(&mut self, session: &mut Session) -> Result<(), CmdError> {
        let inverse: Vec<Op> = self.0.iter().rev().map(Op::inverse).collect();
        replay(session, &inverse)
    }

    fn redo(&mut self, session: &mut Session) -> Result<(), CmdError> {
        replay(session, &self.0)
    }
}

/// Adds a pick to "Recent colors". See [`record_picks`].
#[cfg(test)]
pub(crate) fn record_pick(session: &mut Session, color: Color, now: SystemTime) -> Result<()> {
    record_picks(session, &[color], now)
}

/// Adds picks to "Recent colors" in one config write, making the palette on the first pick.
/// The newest comes first: a color picked again moves to the front rather than showing twice,
/// and at most [`RECENT_MAX`] stay. Not on the undo stack: a pick is never lost.
///
/// The eyedropper (`pick.sample`, `pick.loupe.commit` and `pick.loupe.finish`) calls this with
/// the colors it picked; nothing else adds to it.
pub(crate) fn record_picks(session: &mut Session, picks: &[Color], now: SystemTime) -> Result<()> {
    let now = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    session.config_mut().edit_section(SECTION, |map| {
        let mut store = Store::parse_strict(map)?;
        let id = match store.recent() {
            Some(p) => p.id,
            None => {
                let palette = StoredPalette {
                    id: store.take_id()?,
                    auto: Some(Auto::Recent),
                    palette: Palette::new(RECENT, Vec::new()),
                };
                let id = palette.id;
                store.items.insert(0, palette);
                id
            }
        };
        let colors = &mut store.get_mut(id)?.palette.colors;
        for &color in picks {
            colors.retain(|e| e.color != color);
            let mut entry = PaletteEntry::new(default_color_name(color), color);
            entry.extra.insert(PICKED_AT.into(), json!(now));
            colors.insert(0, entry);
        }
        colors.truncate(RECENT_MAX);
        store.settle();
        store.write_into(map)
    })
}

/// Adds `colors` to the end of the active palette in one config write (a multi-pick). Each
/// gets the nearest color name. `not_found` when there is no active palette.
///
/// The step is recorded as a [`PickedColors`] on the running command's stack (the Pick stack),
/// which tolerates palette edits made in between.
pub(crate) fn add_to_active(session: &mut Session, colors: &[Color]) -> Result<()> {
    if colors.is_empty() {
        return Ok(());
    }
    let ops = session.config_mut().edit_section(SECTION, |map| {
        let mut store = Store::parse_strict(map)?;
        let target = store.named_or_active(None)?;
        let (id, start) = (target.id, target.palette.colors.len());
        let ops: Vec<Op> = colors
            .iter()
            .enumerate()
            .map(|(i, &color)| Op::ColorInsert {
                id,
                at: start + i,
                entry: PaletteEntry::new(default_color_name(color), color),
            })
            .collect();
        store.apply_all(&ops)?;
        store.write_into(map)?;
        Ok(ops)
    })?;
    session.record(Box::new(PickedColors::new(ops)));
    Ok(())
}

/// A multi-pick's palette additions on the Pick undo stack. The palette library may have
/// removed, moved or deleted those colors since (on its own stack), so undo skips the ones
/// that are gone instead of failing the Pick step, and redo puts back only what undo took out.
#[derive(Debug)]
pub(crate) struct PickedColors {
    ops: Vec<Op>,
    /// Which ops are in effect now: undo and redo touch only these.
    live: Vec<bool>,
}

impl PickedColors {
    fn new(ops: Vec<Op>) -> PickedColors {
        let live = vec![true; ops.len()];
        PickedColors { ops, live }
    }

    /// Applies the live ops (inverted for undo, newest first) and marks the ones whose
    /// color or palette is gone as no longer live.
    fn replay(&mut self, session: &mut Session, undo: bool) -> Result<()> {
        let (ops, live) = (&self.ops, &self.live);
        let gone = session.config_mut().edit_section(SECTION, |map| {
            let mut store = Store::parse_strict(map)?;
            let mut order: Vec<usize> = (0..ops.len()).filter(|&i| live[i]).collect();
            if undo {
                order.reverse();
            }
            let mut gone = Vec::new();
            for i in order {
                let op = if undo {
                    ops[i].inverse()
                } else {
                    ops[i].clone()
                };
                match op.apply(&mut store) {
                    Err(e) if e.code == ErrorCode::NotFound => gone.push(i),
                    other => other?,
                }
            }
            store.write_into(map)?;
            Ok(gone)
        })?;
        // Only once the write has gone through, so a failed replay can be retried as it was.
        for i in gone {
            self.live[i] = false;
        }
        Ok(())
    }
}

impl Change for PickedColors {
    fn undo(&mut self, session: &mut Session) -> Result<(), CmdError> {
        self.replay(session, true)
    }

    fn redo(&mut self, session: &mut Session) -> Result<(), CmdError> {
        self.replay(session, false)
    }
}

/// `not_found` unless there is an active palette for a multi-pick to fill.
pub(crate) fn require_active(config: &Config) -> Result<()> {
    let (store, _) = Store::read(config);
    store.named_or_active(None).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn c(r: u8, g: u8, b: u8) -> Color {
        Color::from_rgba8(r, g, b, 255)
    }

    #[test]
    fn a_stored_palette_round_trips_with_unknown_fields() {
        let v = json!({
            "id": 4, "name": "Brand", "x-note": "keep",
            "colors": [{"name": "Blue", "color": {"r": 0.1, "g": 0.2, "b": 0.3, "a": 1.0}, "tag": 1}]
        });
        let p = StoredPalette::deserialize(&v).unwrap();
        assert_eq!(p.id.get(), 4);
        assert_eq!(p.palette.extra["x-note"], "keep");
        assert_eq!(p.palette.colors[0].extra["tag"], 1);
        let back = serde_json::to_value(&p).unwrap();
        assert_eq!(back, v);
        let keys: Vec<&String> = back.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["id", "name", "colors", "x-note"]);
    }

    #[test]
    fn parse_keeps_what_it_can_and_reports_the_rest() {
        let map = json!({
            "active": 9, "next_id": 2,
            "items": [{"id": 5, "name": "A"}, {"name": "no id"}, {"id": 5, "name": "dup"}]
        });
        let (store, problems) = Store::parse(map.as_object().unwrap());
        assert_eq!(store.items().len(), 1);
        assert_eq!(
            store.active(),
            None,
            "active pointing nowhere reads as none"
        );
        assert_eq!(store.next_id.get(), 6, "next_id stays above every id");
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(Store::parse_strict(map.as_object().unwrap()).is_err());
    }

    #[test]
    fn names_are_unique_ignoring_case_and_recent_is_reserved() {
        let mut store = Store::default();
        let p = store.new_palette(Palette::new("Brand", vec![])).unwrap();
        store
            .apply_all(&[Op::Insert { at: 0, palette: p }])
            .unwrap();
        assert!(store.check_name("brand", None).is_err());
        assert_eq!(
            store
                .check_name(" brand ", store.find("Brand").map(|p| p.id))
                .unwrap(),
            "brand"
        );
        assert!(store.check_name("recent COLORS", None).is_err());
        assert!(store.check_name("  ", None).is_err());
        assert!(store.check_name("a\nb", None).is_err());
        assert!(
            store
                .check_name(&"x".repeat(MAX_NAME_CHARS + 1), None)
                .is_err()
        );
        assert_eq!(store.free_name("Brand"), "Brand 2");
        assert_eq!(store.free_name(""), "Palette");
        assert_eq!(store.free_name("Recent colors"), "Picked");
        assert_eq!(store.find("BRAND").unwrap().palette.name, "Brand");
    }

    #[test]
    fn every_op_inverts() {
        let mut store = Store::default();
        let p = store.new_palette(Palette::new("A", vec![])).unwrap();
        let id = p.id;
        let blue = PaletteEntry::new("Blue", c(0, 0, 255));
        let red = PaletteEntry::new("Red", c(255, 0, 0));
        let ops = [
            Op::Insert {
                at: 0,
                palette: p.clone(),
            },
            Op::Activate {
                from: None,
                to: Some(id),
            },
            Op::Rename {
                id,
                from: "A".into(),
                to: "B".into(),
            },
            Op::ColorInsert {
                id,
                at: 0,
                entry: blue.clone(),
            },
            Op::ColorSet {
                id,
                at: 0,
                from: blue.clone(),
                to: red.clone(),
            },
            Op::ColorRemove {
                id,
                at: 0,
                entry: red,
            },
            Op::Activate {
                from: Some(id),
                to: None,
            },
        ];
        let mut states = vec![store.clone()];
        for op in &ops {
            op.apply(&mut store).unwrap();
            states.push(store.clone());
        }
        for (i, op) in ops.iter().enumerate().rev() {
            op.inverse().apply(&mut store).unwrap();
            assert_eq!(store.items, states[i].items, "after undoing op {i}");
            assert_eq!(store.active, states[i].active, "after undoing op {i}");
        }
        let remove = Op::Remove { at: 0, palette: p };
        store.apply_all(&[ops[0].clone()]).unwrap();
        remove.apply(&mut store).unwrap();
        assert!(store.items.is_empty());
        assert!(
            remove.apply(&mut store).is_err(),
            "removing a missing palette fails"
        );
        assert_eq!(store.next_id.get(), 2, "ids are not reused");
    }

    #[test]
    fn ops_find_a_color_that_moved() {
        let mut store = Store::default();
        let p = store.new_palette(Palette::new("A", vec![])).unwrap();
        let id = p.id;
        let a = PaletteEntry::new("a", c(1, 1, 1));
        let b = PaletteEntry::new("b", c(2, 2, 2));
        store
            .apply_all(&[
                Op::Insert { at: 0, palette: p },
                Op::ColorInsert {
                    id,
                    at: 0,
                    entry: a.clone(),
                },
                Op::ColorInsert {
                    id,
                    at: 1,
                    entry: b.clone(),
                },
            ])
            .unwrap();
        // `b` was recorded at 1, but `a` went away since.
        store
            .apply_all(&[Op::ColorRemove {
                id,
                at: 0,
                entry: a,
            }])
            .unwrap();
        Op::ColorRemove {
            id,
            at: 1,
            entry: b.clone(),
        }
        .apply(&mut store)
        .unwrap();
        assert!(
            Op::ColorRemove {
                id,
                at: 0,
                entry: b
            }
            .apply(&mut store)
            .is_err()
        );
    }

    #[test]
    fn picks_fill_recent_colors_newest_first() {
        let mut s = Session::new().unwrap();
        let t0 = UNIX_EPOCH + Duration::from_secs(1_000_000);
        record_pick(&mut s, c(255, 0, 0), t0).unwrap();
        record_pick(&mut s, c(255, 0, 0), t0).unwrap();
        record_pick(&mut s, c(0, 255, 0), t0 + Duration::from_secs(60)).unwrap();
        let (store, _) = Store::read(s.config());
        let recent = store.recent().unwrap();
        assert_eq!(recent.palette.name, RECENT);
        let rgba = |store: &Store| -> Vec<[u8; 4]> {
            store
                .recent()
                .unwrap()
                .palette
                .colors
                .iter()
                .map(|e| e.color.to_rgba8())
                .collect()
        };
        assert_eq!(
            rgba(&store),
            [[0, 255, 0, 255], [255, 0, 0, 255]],
            "newest first, once"
        );
        assert_eq!(recent.palette.colors[1].extra[PICKED_AT], 1_000_000);
        assert_eq!(
            recent.palette.colors[0].name,
            default_color_name(c(0, 255, 0))
        );
        assert_eq!(
            store.active(),
            None,
            "picks do not change the active palette"
        );
        assert!(
            !s.undo().can_undo(crate::History::Palette),
            "picks are not undo steps"
        );

        // Picked again, a color moves to the front; nothing ages out.
        let much_later = t0 + Duration::from_secs(30 * 24 * 60 * 60);
        record_pick(&mut s, c(255, 0, 0), much_later).unwrap();
        let (store, _) = Store::read(s.config());
        assert_eq!(rgba(&store), [[255, 0, 0, 255], [0, 255, 0, 255]]);

        for n in 0..(RECENT_MAX as u8 + 5) {
            record_pick(&mut s, c(n, n, 1), much_later).unwrap();
        }
        let (store, _) = Store::read(s.config());
        let colors = &store.recent().unwrap().palette.colors;
        assert_eq!(colors.len(), RECENT_MAX);
        assert_eq!(
            colors[0].color,
            c(RECENT_MAX as u8 + 4, RECENT_MAX as u8 + 4, 1)
        );
        assert_eq!(store.items().len(), 1, "one Recent colors palette");
    }

    #[test]
    fn recent_colors_stays_first_and_only_loses_colors() {
        let mut s = Session::new().unwrap();
        s.execute("palette.create", json!({"name": "Brand"}))
            .unwrap();
        let t0 = UNIX_EPOCH + Duration::from_secs(5_000_000);
        record_pick(&mut s, c(10, 0, 0), t0).unwrap();
        record_pick(&mut s, c(20, 0, 0), t0).unwrap();
        let (store, _) = Store::read(s.config());
        assert_eq!(
            store.items()[0].palette.name,
            RECENT,
            "first, though made last"
        );
        for (id, params) in [
            ("palette.rename", json!({"name": RECENT, "to": "X"})),
            ("palette.delete", json!({"name": RECENT, "confirm": true})),
            ("palette.activate", json!({"name": RECENT})),
            (
                "palette.color.add",
                json!({"palette": RECENT, "color": "#123456"}),
            ),
            (
                "palette.color.rename",
                json!({"palette": RECENT, "index": 0, "name": "Mine"}),
            ),
            (
                "palette.color.set",
                json!({"palette": RECENT, "index": 0, "color": "#123456"}),
            ),
            (
                "palette.color.move",
                json!({"palette": RECENT, "index": 0, "to_index": 1}),
            ),
            ("palette.move", json!({"name": RECENT, "to_index": 1})),
            ("palette.move", json!({"name": "Brand", "to_index": 0})),
        ] {
            assert!(s.execute(id, params.clone()).is_err(), "{id} {params}");
        }
        // Removing works and undoes, even after a later pick shifted the colors.
        s.execute(
            "palette.color.remove",
            json!({"palette": RECENT, "index": 1}),
        )
        .unwrap();
        record_pick(&mut s, c(30, 0, 0), t0).unwrap();
        s.execute("palette.undo", json!({})).unwrap();
        let (store, _) = Store::read(s.config());
        assert_eq!(store.recent().unwrap().palette.colors.len(), 3);
        // And a color moves out of it into a palette of its own.
        s.execute(
            "palette.color.move",
            json!({"palette": RECENT, "index": 0, "to_palette": "Brand"}),
        )
        .unwrap();
        let (store, _) = Store::read(s.config());
        assert_eq!(store.recent().unwrap().palette.colors.len(), 2);
    }

    #[test]
    fn an_old_picked_today_palette_reads_as_recent_colors() {
        let mut map = Map::new();
        map.insert(
            "items".into(),
            json!([
                {"id": 1, "name": "Brand", "colors": []},
                {"id": 2, "name": "Picked today", "auto": "picked_today", "colors": []}
            ]),
        );
        map.insert("active".into(), json!(2));
        let (store, problems) = Store::parse(&map);
        assert!(problems.is_empty(), "{problems:?}");
        let first = &store.items()[0];
        assert_eq!(
            (first.palette.name.as_str(), first.auto),
            (RECENT, Some(Auto::Recent))
        );
        assert_eq!(
            store.active().map(PaletteId::get),
            Some(1),
            "never the active one"
        );
    }

    #[test]
    fn imported_store_fields_cannot_override_the_id_or_auto() {
        let mut store = Store::default();
        let mut palette = Palette::new("J", vec![]);
        palette.extra.insert("id".into(), json!(99));
        palette.extra.insert("auto".into(), json!("recent"));
        palette.extra.insert("keep".into(), json!(1));
        let p = store.new_palette(palette).unwrap();
        store
            .apply_all(&[Op::Insert { at: 0, palette: p }])
            .unwrap();
        let mut map = Map::new();
        store.write_into(&mut map).unwrap();
        let (back, problems) = Store::parse(&map);
        assert!(problems.is_empty(), "{problems:?}");
        let item = &back.items()[0];
        assert_eq!((item.id.get(), item.auto), (1, None));
        assert_eq!(item.palette.extra["keep"], 1);
    }

    #[test]
    fn palettes_too_large_for_the_config_file_are_refused() {
        let mut store = Store::default();
        let colors: Vec<PaletteEntry> = (0..MAX_COLORS)
            .map(|n| PaletteEntry::new("x".repeat(200), c((n % 256) as u8, 0, 0)))
            .collect();
        let mut map = Map::new();
        for n in 0..3 {
            let p = store
                .new_palette(Palette::new(format!("P{n}"), colors.clone()))
                .unwrap();
            store
                .apply_all(&[Op::Insert { at: n, palette: p }])
                .unwrap();
        }
        let err = store.write_into(&mut map).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams);
        assert!(map.is_empty(), "nothing written");

        // Through commands on an in-memory session: a refused create leaves the section as
        // it was, takes no id and does not change the active palette.
        let mut s = Session::new().unwrap();
        let huge: Vec<Value> = (0..MAX_COLORS)
            .map(|n| json!({"color": format!("#{n:06x}"), "name": "x".repeat(200)}))
            .collect();
        let mut before = None;
        let mut refused = false;
        for n in 0..4 {
            before = s.config().section(SECTION).cloned();
            let params = json!({"name": format!("Big {n}"), "colors": huge});
            if let Err(e) = s.execute("palette.create", params) {
                assert_eq!(e.code, ErrorCode::BadParams);
                refused = true;
                break;
            }
        }
        assert!(refused, "the store never filled up");
        assert_eq!(s.config().section(SECTION).cloned(), before);
    }

    #[test]
    fn free_names_keep_whole_names_and_trim_clipped_ones() {
        let mut store = Store::default();
        let long = format!("{} tail", "a".repeat(MAX_NAME_CHARS - 8 - 1));
        assert_eq!(long.chars().count(), MAX_NAME_CHARS - 4);
        assert_eq!(store.free_name(&long), long, "a free name is not clipped");
        let p = store
            .new_palette(Palette::new(long.clone(), vec![]))
            .unwrap();
        store
            .apply_all(&[Op::Insert { at: 0, palette: p }])
            .unwrap();
        let next = store.free_name(&long);
        assert_eq!(next, format!("{} 2", "a".repeat(MAX_NAME_CHARS - 9)));
        assert!(next.chars().count() <= MAX_NAME_CHARS);
        assert!(store.check_name(&next, None).is_ok());
    }
}
