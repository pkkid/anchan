//! Looks (docs/architecture.md §8): saved presets of every frame setting, kept in the `looks`
//! section of the config file.
//!
//! ```json
//! "looks": {
//!   "items": [
//!     { "name": "Ocean", "frame": { "background": { "kind": "solid", ... }, "padding": 8, ... } }
//!   ]
//! }
//! ```
//!
//! - Looks are addressed by name. Names are unique ignoring case, trimmed, not empty, at most
//!   `shade_color::palette::MAX_NAME_CHARS` characters and free of control characters.
//! - A Look's `frame` is a whole [`FrameSettings`], so applying one sets every frame setting.
//! - Keys Shade does not know, in the section or in a Look, are kept. A Look Shade cannot read
//!   is reported as a `problem` and skipped by reads, but kept on disk; saving over it or
//!   deleting it by name still works.
//! - The `snap.look.*` commands in `cmd/snap_frame.rs` are the only writers. Looks have no undo
//!   stack: saving over a Look needs `confirm`, and deleting one is destructive.
//! - The `snap.default_look` setting names the Look a new capture, paste or opened image starts
//!   with ([`default_frame`]).

use serde::Deserialize;
use serde_json::{Map, Value, json};
use shade_core::{Error, ErrorCode, Result};
use shade_doc::{FrameField, FrameSettings, Op};

use crate::config::Config;
use crate::palettes::clean_name;
use crate::session::Session;

/// The config section Looks live in.
pub const SECTION: &str = "looks";

/// The most Looks the store keeps.
pub const MAX_LOOKS: usize = 256;

/// The setting that names the Look new documents start with.
pub const DEFAULT_LOOK_KEY: &str = "snap.default_look";

/// One saved Look.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// Its name, as saved.
    pub name: String,
    /// Every frame setting it applies.
    pub frame: FrameSettings,
}

impl Look {
    /// What `snap.look.list` reports for it.
    pub fn to_json(&self, default: &str) -> Value {
        json!({
            "name": self.name,
            "default": !default.is_empty() && same_name(&self.name, default),
            "frame": self.frame,
        })
    }
}

/// Reads every Look from `config`, in order, with a message for each one that cannot be read.
pub fn read(config: &Config) -> (Vec<Look>, Vec<String>) {
    let mut looks = Vec::new();
    let mut problems = Vec::new();
    let Some(section) = config.section(SECTION) else {
        return (looks, problems);
    };
    let Some(items) = section.get("items") else {
        return (looks, problems);
    };
    let Some(items) = items.as_array() else {
        problems.push("`looks.items` is not a list".to_owned());
        return (looks, problems);
    };
    for (i, item) in items.iter().enumerate() {
        match parse(item) {
            Ok(look) => looks.push(look),
            Err(e) => problems.push(format!("Look {}: {}", i + 1, e.message)),
        }
    }
    (looks, problems)
}

/// The Look called `name` (ignoring case), or `not_found`.
pub fn find(config: &Config, name: &str) -> Result<Look> {
    let name = name.trim();
    let (looks, _) = read(config);
    if let Some(look) = looks.into_iter().find(|l| same_name(&l.name, name)) {
        return Ok(look);
    }
    // Say so when the Look is there but cannot be read, rather than that it is missing.
    if raw_items(config)
        .iter()
        .any(|item| item_name(item).is_some_and(|n| same_name(n, name)))
    {
        return Err(Error::bad_params(format!(
            "the Look \"{name}\" in the config file cannot be read"
        )));
    }
    Err(Error::not_found(format!("no Look named \"{name}\"")))
}

/// The frame of the Look the `snap.default_look` setting names, or `None` when the setting is
/// empty or names no readable Look. A new capture, paste or opened image starts with it.
pub fn default_frame(session: &Session) -> Option<FrameSettings> {
    let name = default_name(session);
    if name.is_empty() {
        return None;
    }
    find(session.config(), &name).ok().map(|l| l.frame)
}

/// The `snap.default_look` setting, trimmed.
pub fn default_name(session: &Session) -> String {
    session
        .settings()
        .get(DEFAULT_LOOK_KEY)
        .ok()
        .and_then(|v| v.as_str().map(|s| s.trim().to_owned()))
        .unwrap_or_default()
}

/// The one op that sets every frame setting to `frame`.
pub fn frame_op(frame: FrameSettings) -> Op {
    Op::Batch(vec![
        Op::SetFrame(FrameField::Background(frame.background)),
        Op::SetFrame(FrameField::Padding(frame.padding)),
        Op::SetFrame(FrameField::Radius(frame.radius)),
        Op::SetFrame(FrameField::Shadow(frame.shadow)),
        Op::SetFrame(FrameField::Border(frame.border)),
        Op::SetFrame(FrameField::Aspect(frame.aspect)),
        Op::SetFrame(FrameField::Balance(frame.balance)),
    ])
}

/// Saves `frame` as the Look `name`. Saving over an existing Look (same name, ignoring case)
/// needs `confirm`, since Looks have no undo; it keeps the Look's place, its unknown keys and
/// takes the new spelling of the name. Returns the saved Look and whether one was replaced.
pub(crate) fn save(
    config: &mut Config,
    name: &str,
    frame: &FrameSettings,
    confirm: bool,
) -> Result<(Look, bool)> {
    let name = clean_name(name, "Look")?;
    let frame_json = serde_json::to_value(frame)
        .map_err(|e| Error::internal(format!("cannot write a Look: {e}")))?;
    let replaced = config.edit_section(SECTION, |map| {
        let items = items_mut(map)?;
        match items
            .iter()
            .position(|item| item_name(item).is_some_and(|n| same_name(n, &name)))
        {
            Some(i) => {
                if !confirm {
                    return Err(Error::new(
                        ErrorCode::NeedsConfirm,
                        format!(
                            "a Look named \"{name}\" exists and cannot be restored once \
                             replaced; pass \"confirm\": true to replace it"
                        ),
                    ));
                }
                // A name was found, so the item is an object.
                if let Some(obj) = items[i].as_object_mut() {
                    obj.insert("name".into(), json!(name));
                    obj.insert("frame".into(), frame_json);
                }
                Ok(true)
            }
            None => {
                if items.len() >= MAX_LOOKS {
                    return Err(Error::bad_params(format!(
                        "there can be at most {MAX_LOOKS} Looks"
                    )));
                }
                items.push(json!({ "name": name, "frame": frame_json }));
                Ok(false)
            }
        }
    })?;
    let look = Look {
        name,
        frame: frame.clone(),
    };
    Ok((look, replaced))
}

/// Deletes the Look `name` (ignoring case), readable or not. Returns the name it had.
pub(crate) fn delete(config: &mut Config, name: &str) -> Result<String> {
    let name = name.trim().to_owned();
    config.edit_section(SECTION, |map| {
        let items = items_mut(map)?;
        let i = items
            .iter()
            .position(|item| item_name(item).is_some_and(|n| same_name(n, &name)))
            .ok_or_else(|| Error::not_found(format!("no Look named \"{name}\"")))?;
        let old = items.remove(i);
        Ok(item_name(&old).unwrap_or(&name).to_owned())
    })
}

fn parse(item: &Value) -> Result<Look> {
    let name = item_name(item).ok_or_else(|| Error::bad_params("it has no name"))?;
    let name = clean_name(name, "Look")?;
    let frame = item
        .get("frame")
        .ok_or_else(|| Error::bad_params(format!("\"{name}\" has no frame")))?;
    let frame = FrameSettings::deserialize(frame)
        .map_err(|e| Error::bad_params(format!("\"{name}\": {e}")))?;
    Ok(Look { name, frame })
}

fn item_name(item: &Value) -> Option<&str> {
    item.get("name")?.as_str().map(str::trim)
}

fn raw_items(config: &Config) -> &[Value] {
    config
        .section(SECTION)
        .and_then(|s| s.get("items"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn items_mut(map: &mut Map<String, Value>) -> Result<&mut Vec<Value>> {
    let items = map
        .entry("items")
        .or_insert_with(|| Value::Array(Vec::new()));
    items.as_array_mut().ok_or_else(|| {
        Error::new(
            ErrorCode::Io,
            "`looks.items` in the config file is not a list; fix or move it, Shade will not \
             overwrite it",
        )
    })
}

fn same_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_color::palette::MAX_NAME_CHARS;
    use shade_core::Color;
    use shade_doc::Background;

    fn framed() -> FrameSettings {
        FrameSettings {
            background: Background::Solid {
                color: Color::WHITE,
            },
            balance: true,
            ..FrameSettings::default()
        }
    }

    #[test]
    fn save_find_replace_and_delete() {
        let mut c = Config::in_memory();
        let (look, replaced) = save(&mut c, "  Ocean ", &framed(), false).unwrap();
        assert_eq!(look.name, "Ocean");
        assert!(!replaced);
        assert_eq!(find(&c, "ocean").unwrap().frame, framed());
        let err = save(&mut c, "OCEAN", &FrameSettings::default(), false).unwrap_err();
        assert_eq!(err.code, ErrorCode::NeedsConfirm);
        assert_eq!(find(&c, "Ocean").unwrap().frame, framed());
        let (_, replaced) = save(&mut c, "OCEAN", &FrameSettings::default(), true).unwrap();
        assert!(replaced);
        let (looks, _) = read(&c);
        assert_eq!(looks.len(), 1);
        assert_eq!(looks[0].name, "OCEAN");
        assert_eq!(delete(&mut c, "ocean").unwrap(), "OCEAN");
        assert_eq!(find(&c, "Ocean").unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(
            delete(&mut c, "ocean").unwrap_err().code,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn bad_names_are_refused() {
        let mut c = Config::in_memory();
        for bad in ["", "   ", "a\nb"] {
            let err = save(&mut c, bad, &framed(), false).unwrap_err();
            assert_eq!(err.code, ErrorCode::BadParams, "{bad:?}");
        }
        let long = "x".repeat(MAX_NAME_CHARS + 1);
        assert!(save(&mut c, &long, &framed(), false).is_err());
    }

    #[test]
    fn unreadable_looks_are_reported_and_kept() {
        let mut c = Config::in_memory();
        save(&mut c, "Good", &framed(), false).unwrap();
        c.edit_section(SECTION, |map| {
            let items = items_mut(map)?;
            items.push(json!({ "name": "Broken", "frame": { "padding": "lots" } }));
            items.push(json!(42));
            Ok(())
        })
        .unwrap();
        let (looks, problems) = read(&c);
        assert_eq!(looks.len(), 1);
        assert_eq!(problems.len(), 2);
        assert_eq!(find(&c, "broken").unwrap_err().code, ErrorCode::BadParams);
        // Saving over the broken Look repairs it; deleting by name works too.
        save(&mut c, "Broken", &framed(), true).unwrap();
        assert_eq!(find(&c, "Broken").unwrap().frame, framed());
        assert_eq!(raw_items(&c).len(), 3);
    }

    #[test]
    fn unknown_keys_survive_a_replace() {
        let mut c = Config::in_memory();
        c.edit_section(SECTION, |map| {
            map.insert("note".into(), json!("mine"));
            items_mut(map)?.push(json!({
                "name": "Ocean",
                "frame": serde_json::to_value(FrameSettings::default()).unwrap(),
                "tag": 7,
            }));
            Ok(())
        })
        .unwrap();
        save(&mut c, "Ocean", &framed(), true).unwrap();
        let section = c.section(SECTION).unwrap();
        assert_eq!(section["note"], json!("mine"));
        assert_eq!(section["items"][0]["tag"], json!(7));
    }

    #[test]
    fn items_that_are_not_a_list_are_never_overwritten() {
        let mut c = Config::in_memory();
        c.edit_section(SECTION, |map| {
            map.insert("items".into(), json!("nope"));
            Ok(())
        })
        .unwrap();
        let err = save(&mut c, "Ocean", &framed(), false).unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
        assert_eq!(read(&c).1.len(), 1);
    }

    #[test]
    fn the_store_is_capped() {
        let mut c = Config::in_memory();
        for i in 0..MAX_LOOKS {
            save(&mut c, &format!("L{i}"), &framed(), false).unwrap();
        }
        assert_eq!(
            save(&mut c, "one more", &framed(), false).unwrap_err().code,
            ErrorCode::BadParams
        );
    }
}
