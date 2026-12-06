//! The ruler's state (docs/product.md §4): orientation, length, style, lock, readout and blur,
//! and the blur request last sent for the ruler window ([`RulerBlur`]).
//!
//! The ruler has no state of its own beyond a resize drag in progress. Everything it shows is
//! a setting under `ruler.*` (see [`crate::settings::KEYS`]), so each change is saved at once
//! and a new session reads the same ruler back. The `ruler.*` commands change these settings;
//! like `settings.set`, they have no undo stack and return the values they replaced.

use anchan_core::{ErrorCode, Result};
use anchan_platform::RegionRect;
use serde_json::{Map, Value, json};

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
    "blur",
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
/// foreground, opacity, font_size, lock, readout, blur, position }`.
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

/// One blur request: the region to blur, or `None` to drop the blur.
pub type BlurRequest = Option<Vec<RegionRect>>;

/// The ruler's shape in the window that shows it, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RulerShape {
    /// The window's width.
    pub width: u32,
    /// The window's height.
    pub height: u32,
    /// The ruler's corner radius.
    pub radius: u32,
}

/// The ruler window's background blur, as last asked of the platform
/// ([`crate::Session::sync_ruler_blur`]).
///
/// A request goes out only when the region changes. The first sync always sends one, which
/// also learns whether the compositor can blur: once it answers `unsupported` nothing more is
/// asked, and [`RulerBlur::unavailable`] lets the menu and settings say so.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RulerBlur {
    sent: Option<BlurRequest>,
    unsupported: bool,
    hosted: bool,
    held: bool,
}

impl RulerBlur {
    /// The request to send for the blur `on` or off, with the ruler showing as `shape` in the
    /// window the request goes to (`None`: that window does not show the ruler, so any blur
    /// is dropped), or `None` when it was already sent or the compositor cannot blur. While
    /// the blur is held ([`RulerBlur::held`]) it is asked off.
    pub fn next(&self, on: bool, shape: Option<RulerShape>) -> Option<BlurRequest> {
        if self.unsupported {
            return None;
        }
        let want = shape.filter(|_| on && !self.held).map(|s| {
            let side = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
            blur_region(side(s.width), side(s.height), side(s.radius))
        });
        (self.sent.as_ref() != Some(&want)).then_some(want)
    }

    /// Records the platform's answer to `request`. Any answer counts as sent, so a failing
    /// request is not repeated every frame; `unsupported` also stops every later one.
    pub fn answered(&mut self, request: BlurRequest, result: &Result<()>) {
        if let Err(e) = result
            && e.code == ErrorCode::Unsupported
        {
            self.unsupported = true;
        }
        self.sent = Some(request);
    }

    /// Whether the compositor said it cannot blur.
    pub fn unavailable(&self) -> bool {
        self.unsupported
    }

    /// Whether the last request sent asked for a blur.
    pub fn on(&self) -> bool {
        matches!(self.sent, Some(Some(_)))
    }

    /// Whether the ruler showed in the window the last sync went to. A ruler in a window of
    /// its own next to another Anchan window gets no blur (`docs/product.md` §4).
    pub fn hosted(&self) -> bool {
        self.hosted
    }

    pub(crate) fn set_hosted(&mut self, hosted: bool) {
        self.hosted = hosted;
    }

    /// Whether the blur is held off while the compositor moves the ruler
    /// ([`crate::Session::hold_ruler_blur`]).
    pub fn held(&self) -> bool {
        self.held
    }

    pub(crate) fn set_held(&mut self, held: bool) {
        self.held = held;
    }
}

/// The blur region of a ruler `width` x `height` logical pixels with corners of `radius`: one
/// rectangle per row of each rounded corner band and one for the middle, so the blur does not
/// show past the ruler's rounded corners.
pub fn blur_region(width: i32, height: i32, radius: i32) -> Vec<RegionRect> {
    let r = radius.clamp(0, (width.min(height) / 2).max(0));
    let mut rects = Vec::new();
    let rf = r as f32;
    for row in 0..r {
        // How far in the corner's curve is at the middle of this row.
        let dy = rf - row as f32 - 0.5;
        let inset = (rf - (rf * rf - dy * dy).max(0.0).sqrt()).round() as i32;
        let w = width - 2 * inset;
        if w > 0 {
            rects.push(RegionRect {
                x: inset,
                y: row,
                width: w,
                height: 1,
            });
            rects.push(RegionRect {
                x: inset,
                y: height - 1 - row,
                width: w,
                height: 1,
            });
        }
    }
    if height - 2 * r > 0 && width > 0 {
        rects.push(RegionRect {
            x: 0,
            y: r,
            width,
            height: height - 2 * r,
        });
    }
    rects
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

    fn rect(x: i32, y: i32, width: i32, height: i32) -> RegionRect {
        RegionRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_square_ruler_is_one_rectangle() {
        assert_eq!(blur_region(600, 40, 0), vec![rect(0, 0, 600, 40)]);
    }

    #[test]
    fn rounded_corners_are_cut_row_by_row() {
        let r = blur_region(100, 20, 4);
        // The middle band, then two rows per corner row.
        assert_eq!(r.len(), 9);
        assert!(r.contains(&rect(0, 4, 100, 12)));
        // The outer row is inset most, the inner one least.
        let top = r.iter().find(|q| q.y == 0).unwrap();
        let inner = r.iter().find(|q| q.y == 3).unwrap();
        assert!(top.x > inner.x);
        assert_eq!(top.x + top.width, 100 - top.x, "symmetric");
        let bottom = r.iter().find(|q| q.y == 19).unwrap();
        assert_eq!(bottom.x, top.x);
        for q in &r {
            assert!(q.x >= 0 && q.y >= 0 && q.x + q.width <= 100 && q.y + q.height <= 20);
        }
    }

    #[test]
    fn a_huge_radius_is_clamped_to_the_short_side() {
        let r = blur_region(30, 10, 99);
        assert!(!r.is_empty());
        assert!(r.iter().all(|q| q.width > 0 && q.height > 0 && q.y < 10));
        assert!(blur_region(0, 0, 4).is_empty());
    }

    fn shape(width: u32, height: u32) -> Option<RulerShape> {
        Some(RulerShape {
            width,
            height,
            radius: 0,
        })
    }

    #[test]
    fn blur_sends_once_then_only_changes() {
        let mut b = RulerBlur::default();
        let probe = b.next(false, shape(10, 10));
        assert_eq!(probe, Some(None), "the first sync probes, even when off");
        b.answered(None, &Ok(()));
        assert_eq!(b.next(false, shape(10, 10)), None);
        let on = b.next(true, shape(10, 10)).unwrap();
        assert_eq!(on, Some(blur_region(10, 10, 0)));
        b.answered(on, &Ok(()));
        assert!(b.on());
        assert_eq!(b.next(true, shape(10, 10)), None);
        // A resize sends the new region.
        assert!(b.next(true, shape(20, 10)).is_some());
        // The window stops showing the ruler: the blur is dropped.
        assert_eq!(b.next(true, None), Some(None));
    }

    #[test]
    fn unsupported_stops_every_later_request_and_others_are_not_retried() {
        let mut b = RulerBlur::default();
        let req = b.next(true, shape(10, 10)).unwrap();
        b.answered(
            req.clone(),
            &Err(anchan_core::Error::new(ErrorCode::Io, "broken")),
        );
        assert!(!b.unavailable());
        assert_eq!(b.next(true, shape(10, 10)), None);
        let req = b.next(true, shape(50, 10)).unwrap();
        b.answered(
            req,
            &Err(anchan_core::Error::new(ErrorCode::Unsupported, "no")),
        );
        assert!(b.unavailable());
        assert_eq!(b.next(false, shape(10, 10)), None);
        assert_eq!(b.next(true, shape(70, 10)), None);
    }
}
