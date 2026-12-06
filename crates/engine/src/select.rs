//! Snap's own area selector: the frozen screen a capture is chosen from (docs/commands.md,
//! snap, Selection).
//!
//! With a window, `snap.capture` in `area` or `screen` mode captures the whole desktop once,
//! without interaction, and holds it here with the monitor layout. The UI shows the pixels of
//! the monitor its full-screen window lands on (the current monitor). For `area` the user
//! drags out a rectangle there; for `screen` the UI takes that monitor's rectangle at once.
//! Either way it sends `snap.select.commit` with the rectangle, which crops the frozen image
//! into a new document as a capture does; `snap.select.cancel` drops it and changes nothing.

use anchan_core::{Error, PixelRect, ScaleFactor};
use anchan_platform::{MonitorLayout, RgbaImage, Screenshot};
use serde_json::{Value, json};

use crate::session::Session;

/// What a selection is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SelectMode {
    /// The user drags out an area.
    Area,
    /// The whole current monitor, chosen as soon as the window knows its monitor.
    Screen,
}

impl SelectMode {
    /// `"area"` or `"screen"`, as `snap.capture` names the modes.
    pub fn as_str(self) -> &'static str {
        match self {
            SelectMode::Area => "area",
            SelectMode::Screen => "screen",
        }
    }
}

/// An open selection: the frozen desktop, its scale and monitors, and what it is for.
#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    image: RgbaImage,
    scale: ScaleFactor,
    monitors: MonitorLayout,
    mode: SelectMode,
}

impl Selection {
    /// A selection over a fresh whole-desktop screenshot.
    pub(crate) fn new(shot: Screenshot, monitors: MonitorLayout, mode: SelectMode) -> Selection {
        Selection {
            image: shot.image,
            scale: shot.scale,
            monitors,
            mode,
        }
    }

    /// The frozen desktop (every monitor), in physical pixels.
    pub fn image(&self) -> &RgbaImage {
        &self.image
    }

    /// The monitors the frozen desktop shows; empty when unknown (then it is one monitor).
    pub fn monitors(&self) -> &MonitorLayout {
        &self.monitors
    }

    /// What the selection is for.
    pub fn mode(&self) -> SelectMode {
        self.mode
    }

    /// Physical pixels per logical pixel of the frozen image: from the layout when known
    /// (the portal does not say), else what the screenshot reported.
    pub fn scale(&self) -> ScaleFactor {
        self.monitors
            .stage_scale(self.image.width(), self.image.height())
            .and_then(|s| ScaleFactor::new(s).ok())
            .unwrap_or(self.scale)
    }

    /// The pixels of `rect`, which must lie wholly inside the frozen image and hold at least
    /// one pixel (else `bad_params`).
    pub fn crop(&self, rect: PixelRect) -> Result<RgbaImage, Error> {
        let (w, h) = (
            i64::from(self.image.width()),
            i64::from(self.image.height()),
        );
        let inside = rect.x >= 0
            && rect.y >= 0
            && rect.width > 0
            && rect.height > 0
            && i64::from(rect.x) + i64::from(rect.width) <= w
            && i64::from(rect.y) + i64::from(rect.height) <= h;
        let bad = || {
            Error::bad_params(format!(
                "the rectangle {}x{} at ({}, {}) is not inside the {w}x{h} screen",
                rect.width, rect.height, rect.x, rect.y
            ))
        };
        if !inside {
            return Err(bad());
        }
        self.image.crop(rect).ok_or_else(bad)
    }
}

/// The desktop's monitor layout, best effort: a platform that cannot tell gives an empty one,
/// and the frozen image is then taken to be one monitor.
pub(crate) fn monitor_layout(session: &mut Session) -> MonitorLayout {
    session.platform().monitors().layout().unwrap_or_default()
}

/// The monitors as results list them: each one's `name`, logical `x`, `y`, `width`, `height`
/// and `scale`, and `rect`, its pixels in the frozen image.
pub(crate) fn monitors_json(layout: &MonitorLayout, image: &RgbaImage) -> Value {
    let list: Vec<Value> = layout
        .monitors()
        .iter()
        .enumerate()
        .map(|(i, m)| {
            json!({
                "name": m.name,
                "x": m.x,
                "y": m.y,
                "width": m.width,
                "height": m.height,
                "scale": m.scale,
                "rect": layout.pixel_rect(i, image.width(), image.height()),
            })
        })
        .collect();
    Value::Array(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchan_platform::Monitor;

    fn selection(monitors: MonitorLayout) -> Selection {
        let image = RgbaImage::new(4, 2, vec![7; 32]).unwrap();
        Selection::new(
            Screenshot {
                image,
                scale: ScaleFactor::ONE,
            },
            monitors,
            SelectMode::Area,
        )
    }

    fn rect(x: i32, y: i32, width: u32, height: u32) -> PixelRect {
        PixelRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn crops_inside_and_rejects_anything_else() {
        let s = selection(MonitorLayout::default());
        assert_eq!(s.crop(rect(1, 0, 3, 2)).unwrap().width(), 3);
        for bad in [
            rect(-1, 0, 2, 2),
            rect(0, 0, 5, 1),
            rect(0, 1, 1, 2),
            rect(0, 0, 0, 1),
        ] {
            assert_eq!(
                s.crop(bad).unwrap_err().code,
                anchan_core::ErrorCode::BadParams,
                "{bad:?}"
            );
        }
    }

    #[test]
    fn the_scale_comes_from_the_layout_when_known() {
        assert_eq!(
            selection(MonitorLayout::default()).scale(),
            ScaleFactor::ONE
        );
        let half = MonitorLayout::new(vec![Monitor {
            name: "A".into(),
            x: 0,
            y: 0,
            width: 2,
            height: 1,
            scale: 2.0,
        }]);
        let s = selection(half);
        assert_eq!(s.scale().get(), 2.0);
        assert_eq!(s.mode().as_str(), "area");
        let listed = monitors_json(s.monitors(), s.image());
        assert_eq!(listed[0]["rect"]["width"], 4);
    }
}
