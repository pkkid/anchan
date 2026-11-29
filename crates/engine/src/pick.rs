//! The Pick color state: the current color, the model it is edited in, and its "Was" value.
//!
//! The current color is a [`ModelColor`], so it keeps the edited model's own values and never
//! drifts (a hue survives zero saturation). "Was" is the color before the current edit
//! (docs/product.md, Pick editor): every Pick edit sets it to the color the edit started
//! from, except that a run of edits sent with the same `coalesce` key (one slider drag) keeps
//! the value from the start of the run. `pick.revert` restores it.
//!
//! The `pick.*` commands in `cmd/pick.rs` are the only writers; each edit records a
//! [`PickChange`] holding the state before and after, so `pick.undo` puts back the color, the
//! model and the "Was" value together.

use serde_json::{Value, json};
use shade_color::{Format, Model, ModelColor, names};
use shade_core::Color;

use crate::history::Change;
use crate::session::Session;
use crate::spec::CmdError;

/// The color a new session starts on: `#3584E4`, the GNOME accent blue.
pub const DEFAULT_COLOR: [u8; 4] = [0x35, 0x84, 0xE4, 0xFF];

/// The Pick editor's color, held in the session.
#[derive(Debug, Clone, PartialEq)]
pub struct PickState {
    current: ModelColor,
    was: ModelColor,
    /// The `coalesce` key of the edit run in progress, if any. Cleared by undo and redo,
    /// which end a run in the history too.
    run_key: Option<String>,
}

impl Default for PickState {
    fn default() -> Self {
        let [r, g, b, a] = DEFAULT_COLOR;
        let color = ModelColor::from_color(Model::Rgb, Color::from_rgba8(r, g, b, a));
        PickState {
            current: color,
            was: color,
            run_key: None,
        }
    }
}

impl PickState {
    /// The current color, in the model it is being edited in.
    pub fn current(&self) -> ModelColor {
        self.current
    }

    /// The color before the current edit.
    pub fn was(&self) -> ModelColor {
        self.was
    }

    /// The current sRGB color.
    pub fn color(&self) -> Color {
        self.current.color()
    }

    /// The state after an edit to `next`, sent with the given `coalesce` key. "Was" moves to
    /// the color the edit started from, unless the edit continues the run in progress.
    pub(crate) fn edited(&self, next: ModelColor, key: Option<&str>) -> PickState {
        let continues = key.is_some() && self.run_key.as_deref() == key;
        PickState {
            current: next,
            was: if continues { self.was } else { self.current },
            run_key: key.map(str::to_owned),
        }
    }

    /// The state after `pick.revert`: the "Was" color in the current model. "Was" stays, so
    /// reverting twice changes nothing.
    pub(crate) fn reverted(&self) -> PickState {
        PickState {
            current: self.was.to_model(self.current.model()),
            was: self.was,
            run_key: None,
        }
    }

    /// The JSON every Pick edit returns. See docs/commands.md, pick.
    pub fn to_json(&self) -> Value {
        let current = self.current;
        let values: serde_json::Map<String, Value> = current
            .model()
            .channels()
            .iter()
            .zip(current.values())
            .map(|(ch, v)| (ch.name.to_owned(), json!(v)))
            .collect();
        let mut out = color_json(current.color());
        if let Value::Object(map) = &mut out {
            map.insert("model".into(), json!(model_id(current.model())));
            map.insert("values".into(), Value::Object(values));
            map.insert("in_gamut".into(), json!(current.in_gamut()));
            map.insert("was".into(), color_json(self.was.color()));
        }
        out
    }

    fn settled(mut self) -> PickState {
        self.run_key = None;
        self
    }
}

/// A color as command results show it: hex (with alpha when not opaque), the sRGB channels
/// and alpha in `0..=1`, and the nearest color name.
pub fn color_json(color: Color) -> Value {
    json!({
        "hex": Format::Hex.write(color),
        "r": color.r(),
        "g": color.g(),
        "b": color.b(),
        "a": color.a(),
        "name": names::nearest(color).map(|n| n.name),
    })
}

/// The id a model goes by in params and results.
pub fn model_id(model: Model) -> &'static str {
    match model {
        Model::Rgb => "rgb",
        Model::Hsl => "hsl",
        Model::Hsv => "hsv",
        Model::Cmyk => "cmyk",
        Model::Oklab => "oklab",
        Model::Oklch => "oklch",
    }
}

/// One Pick edit on the undo stack: the whole state before and after.
#[derive(Debug)]
pub(crate) struct PickChange {
    pub(crate) before: PickState,
    pub(crate) after: PickState,
}

impl Change for PickChange {
    fn undo(&mut self, session: &mut Session) -> Result<(), CmdError> {
        *session.pick_mut() = self.before.clone().settled();
        Ok(())
    }

    fn redo(&mut self, session: &mut Session) -> Result<(), CmdError> {
        *session.pick_mut() = self.after.clone().settled();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mc(hex: [u8; 3]) -> ModelColor {
        ModelColor::from_color(Model::Rgb, Color::from_rgba8(hex[0], hex[1], hex[2], 255))
    }

    #[test]
    fn was_follows_edits_and_holds_through_a_run() {
        let s = PickState::default();
        let start = s.current();
        let a = s.edited(mc([1, 2, 3]), Some("drag"));
        assert_eq!(a.was(), start);
        let b = a.edited(mc([4, 5, 6]), Some("drag"));
        assert_eq!(b.was(), start, "same key keeps the run's start");
        let c = b.edited(mc([7, 8, 9]), Some("other"));
        assert_eq!(c.was(), mc([4, 5, 6]), "a new key starts a new run");
        let d = c.edited(mc([0, 0, 0]), None);
        assert_eq!(d.was(), mc([7, 8, 9]));
        let e = d.edited(mc([1, 1, 1]), None);
        assert_eq!(e.was(), mc([0, 0, 0]), "no key never continues a run");
    }

    #[test]
    fn revert_restores_was_in_the_current_model_and_is_idempotent() {
        let s = PickState::default().edited(ModelColor::from_color(Model::Hsl, Color::BLACK), None);
        let r = s.reverted();
        assert_eq!(r.current().model(), Model::Hsl);
        assert_eq!(r.color().to_rgba8(), DEFAULT_COLOR);
        assert_eq!(r.reverted(), r);
    }

    #[test]
    fn json_lists_the_model_channels_and_was() {
        let j = PickState::default().to_json();
        assert_eq!(j["hex"], "#3584E4");
        assert_eq!(j["model"], "rgb");
        assert_eq!(j["values"].as_object().map(|m| m.len()), Some(3));
        assert_eq!(j["was"]["hex"], "#3584E4");
        assert_eq!(j["in_gamut"], true);
        assert!(j["name"].is_string());
    }
}
