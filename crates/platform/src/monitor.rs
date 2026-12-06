//! The monitor layout: where each monitor sits on the desktop, and which pixels of a
//! whole-desktop screenshot show it.
//!
//! A desktop screenshot (the Screenshot portal on GNOME) shows every monitor in one image: the
//! union of the monitors' logical rectangles, drawn at one scale for the whole image (GNOME
//! uses the largest monitor scale). So the image does not say where one monitor's pixels are.
//! [`MonitorLayout::pixel_rect`] works it out from the logical layout alone: it scales the
//! union of the logical rectangles to the image's size, which holds for one monitor, monitors
//! side by side, mixed scales (a 1x monitor is upscaled in a 2x image), fractional scales and
//! monitors left of or above the origin.

use anchan_core::PixelRect;

/// One monitor, in the desktop's logical coordinates (what a window of that size in points
/// covers).
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// The connector name, such as `DP-1` or `eDP-1`. Windowing toolkits report the same name.
    pub name: String,
    /// Left edge, in logical pixels; negative for a monitor left of the origin.
    pub x: i32,
    /// Top edge, in logical pixels.
    pub y: i32,
    /// Width in logical pixels.
    pub width: u32,
    /// Height in logical pixels.
    pub height: u32,
    /// Physical pixels per logical pixel on this monitor, such as 1, 1.25 or 2.
    pub scale: f64,
}

impl Monitor {
    /// The right edge, in logical pixels.
    fn right(&self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    /// The bottom edge, in logical pixels.
    fn bottom(&self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }
}

/// Every monitor of the desktop. Empty when the platform cannot tell (X11, no compositor
/// support, a fixture without monitors): then a screenshot is taken to be one monitor.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MonitorLayout {
    monitors: Vec<Monitor>,
}

/// Logical bounds as `(left, top, right, bottom)`.
type Bounds = (i64, i64, i64, i64);

impl MonitorLayout {
    /// A layout of `monitors`, in the platform's order. Monitors with no area are dropped.
    pub fn new(monitors: Vec<Monitor>) -> MonitorLayout {
        let monitors = monitors
            .into_iter()
            .filter(|m| m.width > 0 && m.height > 0)
            .collect();
        MonitorLayout { monitors }
    }

    /// The monitors, in the platform's order.
    pub fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }

    /// Whether the layout is unknown.
    pub fn is_empty(&self) -> bool {
        self.monitors.is_empty()
    }

    /// How many monitors there are.
    pub fn len(&self) -> usize {
        self.monitors.len()
    }

    /// The index of the monitor named `name`.
    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.monitors.iter().position(|m| m.name == name)
    }

    /// The union of every monitor's logical rectangle.
    fn bounds(&self) -> Option<Bounds> {
        let first = self.monitors.first()?;
        let start = (
            i64::from(first.x),
            i64::from(first.y),
            first.right(),
            first.bottom(),
        );
        Some(self.monitors.iter().fold(start, |(l, t, r, b), m| {
            (
                l.min(i64::from(m.x)),
                t.min(i64::from(m.y)),
                r.max(m.right()),
                b.max(m.bottom()),
            )
        }))
    }

    /// Physical pixels per logical pixel across a whole-desktop screenshot `width` × `height`
    /// pixels: the larger of its two axes, or `None` for an unknown layout.
    pub fn stage_scale(&self, width: u32, height: u32) -> Option<f64> {
        let (l, t, r, b) = self.bounds()?;
        let sx = f64::from(width) / (r - l) as f64;
        let sy = f64::from(height) / (b - t) as f64;
        let s = sx.max(sy);
        (s.is_finite() && s > 0.0).then_some(s)
    }

    /// The pixels of monitor `index` in a whole-desktop screenshot of `width` × `height`: its
    /// logical rectangle, moved by the union's origin and scaled by the image's size over the
    /// union's. Neighbouring monitors share their edge, with no gap or overlap. `None` for an
    /// unknown monitor, or one that ends up with no pixels (an image that does not fit the
    /// layout).
    pub fn pixel_rect(&self, index: usize, width: u32, height: u32) -> Option<PixelRect> {
        let m = self.monitors.get(index)?;
        let (l, t, r, b) = self.bounds()?;
        let sx = f64::from(width) / (r - l) as f64;
        let sy = f64::from(height) / (b - t) as f64;
        let edge = |v: i64, origin: i64, s: f64, max: u32| {
            ((v - origin) as f64 * s).round().clamp(0.0, f64::from(max)) as i64
        };
        let x0 = edge(i64::from(m.x), l, sx, width);
        let x1 = edge(m.right(), l, sx, width);
        let y0 = edge(i64::from(m.y), t, sy, height);
        let y1 = edge(m.bottom(), t, sy, height);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some(PixelRect {
            x: i32::try_from(x0).ok()?,
            y: i32::try_from(y0).ok()?,
            width: u32::try_from(x1 - x0).ok()?,
            height: u32::try_from(y1 - y0).ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(name: &str, x: i32, y: i32, width: u32, height: u32, scale: f64) -> Monitor {
        Monitor {
            name: name.into(),
            x,
            y,
            width,
            height,
            scale,
        }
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
    fn one_monitor_is_the_whole_image_at_any_scale() {
        let one = MonitorLayout::new(vec![mon("eDP-1", 0, 0, 1280, 800, 2.0)]);
        assert_eq!(one.pixel_rect(0, 2560, 1600), Some(rect(0, 0, 2560, 1600)));
        assert_eq!(one.stage_scale(2560, 1600), Some(2.0));
        // Fractional: 2560 x 1600 at 1.25 is 2048 x 1280 logical.
        let frac = MonitorLayout::new(vec![mon("eDP-1", 0, 0, 2048, 1280, 1.25)]);
        assert_eq!(frac.pixel_rect(0, 2560, 1600), Some(rect(0, 0, 2560, 1600)));
        assert_eq!(frac.stage_scale(2560, 1600), Some(1.25));
    }

    #[test]
    fn two_monitors_side_by_side_split_the_image() {
        let two = MonitorLayout::new(vec![
            mon("DP-1", 0, 0, 1920, 1080, 1.0),
            mon("DP-2", 1920, 0, 1920, 1080, 1.0),
        ]);
        assert_eq!(two.pixel_rect(0, 3840, 1080), Some(rect(0, 0, 1920, 1080)));
        assert_eq!(
            two.pixel_rect(1, 3840, 1080),
            Some(rect(1920, 0, 1920, 1080))
        );
        assert_eq!(two.index_of("DP-2"), Some(1));
        assert_eq!(two.pixel_rect(2, 3840, 1080), None);
    }

    #[test]
    fn mixed_scales_use_the_image_scale_for_every_monitor() {
        // A 2560 x 1440 panel at 2x (1280 x 720 logical) left of a 1080p monitor at 1x. GNOME
        // draws the whole desktop at 2x: 6400 x 2160.
        let mixed = MonitorLayout::new(vec![
            mon("eDP-1", 0, 0, 1280, 720, 2.0),
            mon("HDMI-1", 1280, 0, 1920, 1080, 1.0),
        ]);
        assert_eq!(mixed.stage_scale(6400, 2160), Some(2.0));
        assert_eq!(
            mixed.pixel_rect(0, 6400, 2160),
            Some(rect(0, 0, 2560, 1440))
        );
        assert_eq!(
            mixed.pixel_rect(1, 6400, 2160),
            Some(rect(2560, 0, 3840, 2160))
        );
        // The same layout captured at 1x (a compositor that draws at the smallest scale).
        assert_eq!(
            mixed.pixel_rect(1, 3200, 1080),
            Some(rect(1280, 0, 1920, 1080))
        );
    }

    #[test]
    fn negative_origins_and_vertical_stacks_map_from_the_union() {
        let layout = MonitorLayout::new(vec![
            mon("DP-1", -1920, 180, 1920, 1080, 1.0),
            mon("DP-2", 0, 0, 2560, 1440, 1.0),
            mon("DP-3", 0, -1080, 1920, 1080, 1.0),
        ]);
        // Union: x -1920..2560 (4480), y -1080..1440 (2520).
        assert_eq!(
            layout.pixel_rect(0, 4480, 2520),
            Some(rect(0, 1260, 1920, 1080))
        );
        assert_eq!(
            layout.pixel_rect(1, 4480, 2520),
            Some(rect(1920, 1080, 2560, 1440))
        );
        assert_eq!(
            layout.pixel_rect(2, 4480, 2520),
            Some(rect(1920, 0, 1920, 1080))
        );
    }

    #[test]
    fn fractional_neighbours_share_their_edge() {
        // 1.25 and 1.5 side by side, drawn at 1.5: edges round to the same pixel.
        let layout = MonitorLayout::new(vec![
            mon("A", 0, 0, 1229, 768, 1.25),
            mon("B", 1229, 0, 1707, 960, 1.5),
        ]);
        let (w, h) = (4404, 1440);
        let a = layout.pixel_rect(0, w, h).unwrap();
        let b = layout.pixel_rect(1, w, h).unwrap();
        assert_eq!(i64::from(a.x) + i64::from(a.width), i64::from(b.x));
        assert_eq!(i64::from(b.x) + i64::from(b.width), i64::from(w));
    }

    #[test]
    fn empty_and_degenerate_layouts_give_nothing() {
        let empty = MonitorLayout::default();
        assert!(empty.is_empty());
        assert_eq!(empty.pixel_rect(0, 100, 100), None);
        assert_eq!(empty.stage_scale(100, 100), None);
        let zero = MonitorLayout::new(vec![mon("X", 0, 0, 0, 10, 1.0)]);
        assert!(zero.is_empty(), "a monitor with no area is dropped");
        let one = MonitorLayout::new(vec![mon("A", 0, 0, 10, 10, 1.0)]);
        assert_eq!(one.pixel_rect(0, 0, 0), None, "an empty image");
        assert_eq!(one.len(), 1);
    }
}
