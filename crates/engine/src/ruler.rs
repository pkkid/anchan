//! The ruler's state (docs/product.md §4): orientation, length, style, lock and readout.
//!
//! The ruler has no state of its own beyond a resize drag in progress. Everything it shows is
//! a setting under `ruler.*` (see [`crate::settings::KEYS`]), so each change is saved at once
//! and a new session reads the same ruler back. The `ruler.*` commands change these settings;
//! like `settings.set`, they have no undo stack and return the values they replaced.

use serde_json::{Map, Value, json};
use shade_core::Result;

use crate::settings::Settings;

/// The ruler settings, as the field names [`state`] uses. Each is the key `ruler.<field>`.
pub const FIELDS: &[&str] = &[
    "orientation",
    "length",
    "thickness",
    "preset",
    "background",
    "foreground",
    "opacity",
    "font_size",
    "lock",
    "readout",
    "position",
];

/// The fields a preset sets and `ruler.style.set` takes: the ruler's appearance.
pub const STYLE_FIELDS: &[&str] = &[
    "background",
    "foreground",
    "opacity",
    "thickness",
    "font_size",
];

/// The settings key for a ruler field.
pub fn key(field: &str) -> String {
    format!("ruler.{field}")
}

/// Every ruler setting, as `{ orientation, length, thickness, preset, background,
/// foreground, opacity, font_size, lock, readout, position }`.
pub fn state(settings: &Settings<'_>) -> Result<Value> {
    let mut map = Map::new();
    for field in FIELDS {
        map.insert((*field).to_owned(), settings.get(&key(field))?);
    }
    Ok(Value::Object(map))
}

/// The other orientation.
pub fn rotated(orientation: &str) -> &'static str {
    if orientation == "vertical" {
        "horizontal"
    } else {
        "vertical"
    }
}

/// A named ruler style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// White with black ticks. The default style.
    Paper,
    /// Near black with white ticks.
    Ink,
    /// Yellow with dark ticks.
    Highlighter,
    /// Mostly clear white with white ticks, for dark backgrounds.
    Glass,
}

/// One preset's values for each of [`STYLE_FIELDS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    /// Background color, uppercase hex.
    pub background: &'static str,
    /// Tick and number color, uppercase hex.
    pub foreground: &'static str,
    /// Background opacity, 0 to 100 percent.
    pub opacity: i64,
    /// Thickness in px.
    pub thickness: i64,
    /// Font size in pt.
    pub font_size: i64,
}

impl Preset {
    /// Every preset, in menu order.
    pub const ALL: [Preset; 4] = [
        Preset::Paper,
        Preset::Ink,
        Preset::Highlighter,
        Preset::Glass,
    ];

    /// The id `ruler.preset` stores.
    pub const fn id(self) -> &'static str {
        match self {
            Preset::Paper => "paper",
            Preset::Ink => "ink",
            Preset::Highlighter => "highlighter",
            Preset::Glass => "glass",
        }
    }

    /// The preset with this id.
    pub fn from_id(id: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.id() == id)
    }

    /// The values it sets. Thickness and font size are the same in every preset, so applying
    /// one also puts them back to their defaults.
    pub const fn style(self) -> Style {
        let (background, foreground, opacity) = match self {
            Preset::Paper => ("#FFFFFF", "#000000", 85),
            Preset::Ink => ("#1E1E1E", "#FFFFFF", 85),
            Preset::Highlighter => ("#F6D32D", "#1E1E1E", 85),
            Preset::Glass => ("#FFFFFF", "#FFFFFF", 25),
        };
        Style {
            background,
            foreground,
            opacity,
            thickness: 40,
            font_size: 11,
        }
    }
}

impl Style {
    /// `(field, value)` for each of [`STYLE_FIELDS`], in that order.
    pub fn fields(self) -> [(&'static str, Value); 5] {
        [
            ("background", json!(self.background)),
            ("foreground", json!(self.foreground)),
            ("opacity", json!(self.opacity)),
            ("thickness", json!(self.thickness)),
            ("font_size", json!(self.font_size)),
        ]
    }
}

/// A resize drag in progress: `ruler.length.set` calls sent with the same `coalesce` key in a
/// row are one change, so their `previous` is the length from before the drag.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RulerDrag {
    /// The drag's `coalesce` key, the length before it, and the length it last saved.
    current: Option<(String, Value, Value)>,
}

impl RulerDrag {
    /// Called after each saved `ruler.length.set` with its `coalesce` key, the length it
    /// replaced and the length it saved. Returns the length from before the change (or the
    /// whole drag, when it joins one). A step joins only when nothing else changed the length
    /// since the last one, such as `settings.set` or another process.
    pub fn previous(&mut self, key: Option<&str>, replaced: Value, saved: Value) -> Value {
        match (key, &mut self.current) {
            (Some(key), Some((open, start, last))) if open == key && *last == replaced => {
                *last = saved;
                start.clone()
            }
            (Some(key), _) => {
                self.current = Some((key.to_owned(), replaced.clone(), saved));
                replaced
            }
            (None, _) => {
                self.current = None;
                replaced
            }
        }
    }

    /// Ends any drag: the next `ruler.length.set` starts a new change. Every other ruler
    /// change calls this, so a drag never spans one.
    pub fn end(&mut self) {
        self.current = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::settings::{KEYS, RULER_PRESETS, spec};

    #[test]
    fn every_field_is_a_setting_and_every_ruler_setting_is_a_field() {
        for field in FIELDS {
            assert!(spec(&key(field)).is_ok(), "{field}");
        }
        let ruler: Vec<&str> = KEYS
            .iter()
            .filter_map(|s| s.key.strip_prefix("ruler."))
            .collect();
        assert_eq!(ruler.len(), FIELDS.len());
        for field in ruler {
            assert!(FIELDS.contains(&field), "{field}");
        }
        for field in STYLE_FIELDS {
            assert!(FIELDS.contains(field), "{field}");
        }
    }

    #[test]
    fn presets_match_the_setting_and_paper_is_the_default() {
        let ids: Vec<&str> = Preset::ALL.iter().map(|p| p.id()).collect();
        assert_eq!(ids, RULER_PRESETS);
        for p in Preset::ALL {
            assert_eq!(Preset::from_id(p.id()), Some(p));
        }
        assert_eq!(Preset::from_id("custom"), None);
        let config = Config::in_memory();
        let s = Settings::of(&config);
        assert_eq!(s.get("ruler.preset").unwrap(), "paper");
        for (field, value) in Preset::Paper.style().fields() {
            assert_eq!(s.get(&key(field)).unwrap(), value, "{field}");
        }
    }

    #[test]
    fn every_preset_value_is_valid_and_stored_as_given() {
        let mut config = Config::in_memory();
        let mut s = crate::settings::SettingsMut::of(&mut config);
        for p in Preset::ALL {
            let fields = p.style().fields();
            let names: Vec<&str> = fields.iter().map(|(f, _)| *f).collect();
            assert_eq!(names, STYLE_FIELDS);
            for (field, value) in fields {
                s.set(&key(field), &value).unwrap();
                assert_eq!(s.read().get(&key(field)).unwrap(), value, "{field}");
            }
        }
    }

    #[test]
    fn rotated_swaps() {
        assert_eq!(rotated("horizontal"), "vertical");
        assert_eq!(rotated("vertical"), "horizontal");
    }

    #[test]
    fn a_drag_keeps_its_start_until_the_key_changes() {
        let mut d = RulerDrag::default();
        let mut step = |key: Option<&str>, from: i64, to: i64| -> Value {
            d.previous(key, json!(from), json!(to))
        };
        assert_eq!(step(Some("a"), 600, 610), 600);
        assert_eq!(step(Some("a"), 610, 620), 600);
        assert_eq!(step(Some("a"), 620, 630), 600);
        assert_eq!(step(Some("b"), 630, 640), 630);
        assert_eq!(step(Some("b"), 640, 650), 630);
        assert_eq!(step(None, 650, 660), 650);
        assert_eq!(step(Some("b"), 660, 670), 660);
        // Something else set the length to 700 between two steps: a new change starts.
        assert_eq!(step(Some("b"), 700, 710), 700);
        assert_eq!(step(Some("b"), 710, 720), 700);
        d.end();
        assert_eq!(d.previous(Some("b"), json!(720), json!(730)), 720);
    }
}
