//! Which monitor a full-screen capture window (the loupe, the area selector) is on, and the
//! 1:1 map between its points and the frozen desktop's pixels of that monitor.
//!
//! Wayland tells a client no pointer position, but the compositor puts a new full-screen
//! window on the current monitor. So the current monitor is the one the window lands on:
//!
//! - The root viewport's native window names its monitor ([`Probe::root`], read from winit in
//!   [`crate::AnchanApp`]'s `ui`).
//! - eframe gives no native window for other viewports, only their monitor's size in points
//!   and their scale ([`egui::ViewportInfo`]). [`find`] matches those against the layout. Two
//!   identical monitors leave a tie: the root window's monitor wins if it is one of them (the
//!   person was just using Anchan there), else the first, and then the window is moved there
//!   ([`Found::force`], `ViewportCommand::SetMonitor`) so the map is right whatever the
//!   compositor chose.
//!
//! [`area`] then picks that monitor's pixels out of the frozen desktop
//! (`MonitorLayout::pixel_rect`), and [`Mapping`] maps the window onto them.

use anchan_core::{PixelRect, RgbaImage};
use anchan_engine::MonitorLayout;
use egui::{Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};

/// What the windowing system says about monitors, from the root viewport's native window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probe {
    /// The name of the monitor the root window is on, once the compositor said.
    pub root: Option<String>,
    /// Every monitor's name, in the order `ViewportCommand::SetMonitor` counts them.
    pub order: Vec<String>,
}

/// The monitor a capture window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// Its index in the layout.
    pub index: usize,
    /// Move the window to this monitor (a `SetMonitor` index): the match was a tie.
    pub force: Option<usize>,
}

/// How close a viewport's monitor size (points) and scale must be to a layout monitor's.
const SIZE_SLACK: f32 = 1.5;
const SCALE_SLACK: f64 = 0.02;

/// The monitor a full-screen capture window is on.
///
/// - `is_root`: the window is the root viewport, whose monitor [`Probe::root`] names.
/// - `seen`: else, its viewport's `(monitor_size, native_pixels_per_point)`, when known.
///
/// `None` while it cannot tell yet (the compositor has not placed the window). A layout of
/// one monitor is always that one; an empty layout has none (the frozen image is one monitor,
/// see [`area`]).
pub fn find(
    layout: &MonitorLayout,
    probe: &Probe,
    is_root: bool,
    seen: Option<(Vec2, f32)>,
) -> Option<Found> {
    let at = |index| Found { index, force: None };
    match layout.len() {
        0 => return None,
        1 => return Some(at(0)),
        _ => {}
    }
    let root = probe.root.as_deref().and_then(|n| layout.index_of(n));
    if is_root {
        return root.map(at);
    }
    let Some((size, scale)) = seen else {
        // Nothing seen (an embedded viewport in the test harness): the root's monitor.
        return root.map(at);
    };
    let matching = |with_scale: bool| -> Vec<usize> {
        layout
            .monitors()
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                (m.width as f32 - size.x).abs() <= SIZE_SLACK
                    && (m.height as f32 - size.y).abs() <= SIZE_SLACK
                    && (!with_scale || (m.scale - f64::from(scale)).abs() <= SCALE_SLACK)
            })
            .map(|(i, _)| i)
            .collect()
    };
    let mut candidates = matching(true);
    if candidates.is_empty() {
        // A toolkit that reports another scale than the layout (no fractional scaling).
        candidates = matching(false);
    }
    match candidates.as_slice() {
        // Nothing fits: put the window on the root's monitor, where the map is known.
        [] => root.map(|index| forced(layout, probe, index)),
        [one] => Some(at(*one)),
        many => {
            let index = root.filter(|r| many.contains(r)).unwrap_or(many[0]);
            Some(forced(layout, probe, index))
        }
    }
}

/// Monitor `index`, with the window moved there.
pub fn forced(layout: &MonitorLayout, probe: &Probe, index: usize) -> Found {
    let name = layout.monitors().get(index).map(|m| m.name.as_str());
    Found {
        index,
        force: name.and_then(|name| probe.order.iter().position(|n| n == name)),
    }
}

/// The pixels of the frozen `width` × `height` desktop the window shows: the whole image when
/// the layout is unknown, else the pixels of monitor `found`. `None` while the monitor is not
/// known yet.
pub fn area(
    layout: &MonitorLayout,
    width: u32,
    height: u32,
    found: Option<Found>,
) -> Option<PixelRect> {
    if width == 0 || height == 0 {
        return None;
    }
    if layout.is_empty() {
        return Some(PixelRect {
            x: 0,
            y: 0,
            width,
            height,
        });
    }
    layout.pixel_rect(found?.index, width, height)
}

/// The map between a full-screen window and the frozen desktop's pixels of its monitor.
/// Positions in pixels are fractional: pixel `(x, y)` covers `x..x + 1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mapping {
    /// The window, in points.
    pub window: Rect,
    /// The pixels it shows.
    pub pixels: PixelRect,
}

impl Mapping {
    /// Pixels per point on each axis.
    pub fn per_point(&self) -> Vec2 {
        let w = self.window.width().max(1.0);
        let h = self.window.height().max(1.0);
        vec2(self.pixels.width as f32 / w, self.pixels.height as f32 / h)
    }

    /// The pixel position under a window point.
    pub fn pixel_at(&self, pos: Pos2) -> Vec2 {
        let d = pos - self.window.min;
        let s = self.per_point();
        vec2(
            self.pixels.x as f32 + d.x * s.x,
            self.pixels.y as f32 + d.y * s.y,
        )
    }

    /// The window point of a pixel position.
    pub fn point_of(&self, px: Vec2) -> Pos2 {
        let s = self.per_point();
        pos2(
            self.window.min.x + (px.x - self.pixels.x as f32) / s.x,
            self.window.min.y + (px.y - self.pixels.y as f32) / s.y,
        )
    }

    /// The window rectangle covering pixels `x0..x1`, `y0..y1`.
    pub fn rect_of(&self, x0: i64, y0: i64, x1: i64, y1: i64) -> Rect {
        Rect::from_min_max(
            self.point_of(vec2(x0 as f32, y0 as f32)),
            self.point_of(vec2(x1 as f32, y1 as f32)),
        )
    }

    /// The pixel position kept on the monitor (inside its last pixel).
    pub fn clamp(&self, px: Vec2) -> Vec2 {
        let p = self.pixels;
        let max = |start: i32, len: u32| start as f32 + len.saturating_sub(1) as f32;
        vec2(
            px.x.clamp(p.x as f32, max(p.x, p.width)),
            px.y.clamp(p.y as f32, max(p.y, p.height)),
        )
    }

    /// The whole pixel a position lies in, on the monitor.
    pub fn pixel(&self, px: Vec2) -> (u32, u32) {
        let t = self.clamp(px);
        (t.x.max(0.0).floor() as u32, t.y.max(0.0).floor() as u32)
    }

    /// The monitor's middle pixel.
    pub fn center(&self) -> Vec2 {
        let p = self.pixels;
        vec2(
            p.x as f32 + (p.width / 2) as f32,
            p.y as f32 + (p.height / 2) as f32,
        )
    }

    /// The monitor's pixel edges as `(left, top, right, bottom)`, right and bottom exclusive.
    pub fn edges(&self) -> (i64, i64, i64, i64) {
        let p = self.pixels;
        (
            i64::from(p.x),
            i64::from(p.y),
            i64::from(p.x) + i64::from(p.width),
            i64::from(p.y) + i64::from(p.height),
        )
    }
}

/// The frozen monitor as a texture, drawn 1:1 under a capture window's content so the window
/// looks like the desktop it froze (the loupe and the selector). The texture is made once per
/// image and area.
#[derive(Clone, Default)]
pub struct Backdrop {
    /// The texture, with the image's buffer address and the area it was made for.
    shown: Option<((usize, PixelRect), TextureHandle)>,
}

impl Backdrop {
    /// Paints `map`'s pixels of `image` over `map`'s window.
    pub fn paint(&mut self, ui: &Ui, image: &RgbaImage, map: &Mapping) {
        let key = (image.pixels().as_ptr() as usize, map.pixels);
        let texture = match &self.shown {
            Some((k, tex)) if *k == key => Some(tex.clone()),
            _ => image.crop(map.pixels).and_then(|crop| {
                let size = [
                    usize::try_from(crop.width()).ok()?,
                    usize::try_from(crop.height()).ok()?,
                ];
                let pixels = ColorImage::from_rgba_unmultiplied(size, crop.pixels());
                let tex =
                    ui.ctx()
                        .load_texture("anchan-frozen-desktop", pixels, TextureOptions::NEAREST);
                self.shown = Some((key, tex.clone()));
                Some(tex)
            }),
        };
        if let Some(texture) = texture {
            ui.painter_at(map.window).image(
                texture.id(),
                map.window,
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchan_engine::Monitor;

    fn mon(name: &str, x: i32, width: u32, height: u32, scale: f64) -> Monitor {
        Monitor {
            name: name.into(),
            x,
            y: 0,
            width,
            height,
            scale,
        }
    }

    fn probe(root: Option<&str>, order: &[&str]) -> Probe {
        Probe {
            root: root.map(str::to_owned),
            order: order.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn the_root_window_is_found_by_name() {
        let layout = MonitorLayout::new(vec![
            mon("DP-1", 0, 1920, 1080, 1.0),
            mon("DP-2", 1920, 1920, 1080, 1.0),
        ]);
        let p = probe(Some("DP-2"), &["DP-1", "DP-2"]);
        assert_eq!(
            find(&layout, &p, true, None),
            Some(Found {
                index: 1,
                force: None
            })
        );
        assert_eq!(find(&layout, &probe(None, &[]), true, None), None, "wait");
    }

    #[test]
    fn a_child_window_is_matched_by_size_and_scale() {
        let layout = MonitorLayout::new(vec![
            mon("eDP-1", 0, 2048, 1280, 1.25),
            mon("DP-1", 2048, 1920, 1080, 1.0),
        ]);
        let p = probe(Some("DP-1"), &["eDP-1", "DP-1"]);
        let on_laptop = Some((vec2(2048.0, 1280.0), 1.25));
        assert_eq!(find(&layout, &p, false, on_laptop).unwrap().index, 0);
        let on_hdmi_at_2x = Some((vec2(1920.0, 1080.0), 2.0));
        assert_eq!(
            find(&layout, &p, false, on_hdmi_at_2x).unwrap().index,
            1,
            "the size alone, when the scale differs"
        );
        assert_eq!(
            find(&layout, &p, false, Some((vec2(5.0, 5.0), 1.0))),
            Some(Found {
                index: 1,
                force: Some(1)
            }),
            "no match: moved to the root's monitor"
        );
        assert_eq!(
            find(
                &layout,
                &probe(None, &[]),
                false,
                Some((vec2(5.0, 5.0), 1.0))
            ),
            None
        );
        assert_eq!(find(&layout, &p, false, None).unwrap().index, 1, "harness");
    }

    #[test]
    fn identical_monitors_prefer_the_roots_and_force_the_choice() {
        let layout = MonitorLayout::new(vec![
            mon("DP-1", 0, 1920, 1080, 1.0),
            mon("DP-2", 1920, 1920, 1080, 1.0),
        ]);
        let seen = Some((vec2(1920.0, 1080.0), 1.0));
        let on_two = probe(Some("DP-2"), &["DP-2", "DP-1"]);
        assert_eq!(
            find(&layout, &on_two, false, seen),
            Some(Found {
                index: 1,
                force: Some(0)
            })
        );
        let nowhere = probe(None, &["DP-1", "DP-2"]);
        assert_eq!(
            find(&layout, &nowhere, false, seen),
            Some(Found {
                index: 0,
                force: Some(0)
            })
        );
    }

    #[test]
    fn the_area_is_the_whole_image_or_the_monitors_pixels() {
        let empty = MonitorLayout::default();
        assert_eq!(
            area(&empty, 10, 5, None),
            Some(PixelRect {
                x: 0,
                y: 0,
                width: 10,
                height: 5
            })
        );
        assert_eq!(find(&empty, &Probe::default(), true, None), None);
        let two = MonitorLayout::new(vec![mon("A", 0, 5, 5, 1.0), mon("B", 5, 5, 5, 1.0)]);
        assert_eq!(area(&two, 10, 5, None), None, "not known yet");
        let b = Found {
            index: 1,
            force: None,
        };
        assert_eq!(area(&two, 10, 5, Some(b)).unwrap().x, 5);
        assert_eq!(area(&two, 0, 5, Some(b)), None);
    }

    #[test]
    fn the_mapping_is_one_to_one_on_the_monitor() {
        // The right monitor of two, at 2x: 960 x 540 points over 1920 x 1080 pixels.
        let m = Mapping {
            window: Rect::from_min_size(Pos2::ZERO, vec2(960.0, 540.0)),
            pixels: PixelRect {
                x: 1920,
                y: 0,
                width: 1920,
                height: 1080,
            },
        };
        assert_eq!(m.per_point(), vec2(2.0, 2.0));
        assert_eq!(m.pixel_at(pos2(10.0, 5.0)), vec2(1940.0, 10.0));
        assert_eq!(m.point_of(vec2(1940.0, 10.0)), pos2(10.0, 5.0));
        assert_eq!(m.pixel(m.pixel_at(pos2(10.25, 5.75))), (1940, 11));
        assert_eq!(m.pixel(vec2(0.0, 5000.0)), (1920, 1079), "clamped");
        assert_eq!(m.center(), vec2(2880.0, 540.0));
        assert_eq!(m.edges(), (1920, 0, 3840, 1080));
        assert_eq!(
            m.rect_of(1920, 0, 1922, 2),
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))
        );
    }
}
