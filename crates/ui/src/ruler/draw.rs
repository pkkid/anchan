//! Paints the ruler (docs/product.md §4, docs/ux-guidelines.md §7 Ruler): the translucent
//! background, the ticks and numbers in the foreground color, and, while the pointer is over
//! it, the cursor readout in the accent color.
//!
//! Every mark comes from `anchan_measure`, which places it on the physical pixel grid; this
//! module only converts those rects to points and paints them. The ruler counts physical px,
//! the unit `ruler.length` is saved in (a window `n` points long at `ppp` is `n * ppp` px), so
//! the numbers agree with the saved length at any display scale.

use anchan_core::{PixelRect, ScaleFactor};
use anchan_engine::Session;
use anchan_measure::{Orientation, Readout, Ruler};
use anchan_ui_kit::Tokens;
use anchan_ui_kit::widgets::on_fill;
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use serde_json::Value;

/// The ruler's corner radius, in points (the mockup's).
pub const RADIUS: u8 = 4;
/// The readout box's corner radius, in points.
pub const BOX_RADIUS: u8 = 6;
/// The unit shown at the start of a horizontal ruler.
pub const UNIT: &str = "px";

/// What the ruler looks like, from its `ruler.*` settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Horizontal (`ruler.orientation`), else vertical.
    pub horizontal: bool,
    /// `ruler.background`.
    pub background: Color32,
    /// `ruler.foreground`: ticks and numbers.
    pub foreground: Color32,
    /// `ruler.opacity`, 0 to 1: the background's opacity.
    pub opacity: f32,
    /// `ruler.font_size`, in logical px.
    pub font_size: f32,
    /// `ruler.readout`: show the cursor readout.
    pub readout: bool,
}

impl Style {
    /// Reads the `ruler.*` settings; a setting that cannot be read keeps the Paper default, and
    /// a background that cannot be read is the window background.
    pub fn read(session: &Session, tokens: &Tokens) -> Style {
        let settings = session.settings();
        let get = |key: &str| settings.get(key).unwrap_or(Value::Null);
        let color = |key: &str| get(key).as_str().and_then(crate::app::hex_color);
        Style {
            horizontal: get("ruler.orientation").as_str() != Some("vertical"),
            background: color("ruler.background").unwrap_or(tokens.colors.window_bg),
            foreground: color("ruler.foreground").unwrap_or(tokens.colors.fg),
            opacity: (get("ruler.opacity").as_f64().unwrap_or(85.0) / 100.0).clamp(0.0, 1.0) as f32,
            font_size: get("ruler.font_size").as_f64().unwrap_or(11.0) as f32,
            readout: get("ruler.readout").as_bool().unwrap_or(true),
        }
    }
}

/// The measure geometry of a ruler filling `rect` (points) at `ppp` pixels per point, in
/// physical px at measure's scale 1, clamped into what `anchan_measure` accepts. `None` for a
/// ruler too small or a bad scale.
pub fn ruler(rect: Rect, horizontal: bool, ppp: f32) -> Option<Ruler> {
    let (along, across) = if horizontal {
        (rect.width(), rect.height())
    } else {
        (rect.height(), rect.width())
    };
    let orientation = if horizontal {
        Orientation::Horizontal
    } else {
        Orientation::Vertical
    };
    if !(ppp.is_finite() && ppp > 0.0) {
        return None;
    }
    let px = |points: f32| (f64::from(points) * f64::from(ppp)).round();
    let length = px(along).min(anchan_measure::MAX_LENGTH);
    let thickness = px(across).clamp(anchan_measure::MIN_THICKNESS, anchan_measure::MAX_THICKNESS);
    Ruler::new(orientation, length, thickness, ScaleFactor::ONE).ok()
}

/// Paints the ruler over `rect`, with the readout for `pointer` (screen points) when it is
/// over the ruler and the readout is on.
pub fn paint(painter: &Painter, rect: Rect, style: &Style, pointer: Option<Pos2>, tokens: &Tokens) {
    let ppp = painter.ctx().pixels_per_point();
    let fill = style.background.gamma_multiply(style.opacity);
    painter.rect_filled(rect, RADIUS, fill);
    let border = style.foreground.gamma_multiply(0.2);
    painter.rect_stroke(
        rect,
        RADIUS,
        Stroke::new(1.0 / ppp, border),
        StrokeKind::Inside,
    );

    let Some(ruler) = ruler(rect, style.horizontal, ppp) else {
        return;
    };
    let font_size = f64::from(style.font_size * ppp)
        .clamp(anchan_measure::MIN_FONT_SIZE, anchan_measure::MAX_FONT_SIZE);
    let to_points = |r: PixelRect| pixel_rect(rect.min, r, ppp);

    if let Ok(layout) = anchan_measure::layout(&ruler, font_size) {
        for tick in &layout.ticks {
            painter.rect_filled(to_points(tick.rect), 0.0, style.foreground);
        }
        for label in &layout.labels {
            let center = rect.min
                + Vec2::new(
                    (label.rect.x() + label.rect.width() / 2.0) as f32,
                    (label.rect.y() + label.rect.height() / 2.0) as f32,
                ) / ppp;
            let font = FontId::monospace(label.font_size as f32 / ppp);
            painter.text(
                center,
                Align2::CENTER_CENTER,
                &label.text,
                font,
                style.foreground,
            );
        }
        // The unit sits before the first number, where it does not crowd a tick label.
        let unit_room = layout
            .labels
            .first()
            .map_or(rect.width(), |l| (l.rect.x() as f32) / ppp);
        let unit_font = FontId::monospace(style.font_size * 0.9);
        if style.horizontal && unit_room > style.font_size * 4.0 {
            let at = Pos2::new(rect.min.x + 4.0, rect.center().y);
            painter.text(
                at,
                Align2::LEFT_CENTER,
                UNIT,
                unit_font,
                style.foreground.gamma_multiply(0.6),
            );
        }
    }

    let Some(pointer) = pointer.filter(|p| style.readout && rect.contains(*p)) else {
        return;
    };
    let local = (pointer - rect.min) * ppp;
    let Some(readout) = fitted_readout(&ruler, local, font_size) else {
        return;
    };
    let accent = tokens.colors.accent_bg;
    painter.rect_filled(to_points(readout.line), 0.0, accent);
    let r = readout.rect;
    let min = rect.min + Vec2::new(r.x() as f32, r.y() as f32) / ppp;
    let size = Vec2::new(r.width() as f32, r.height() as f32) / ppp;
    let box_rect = Rect::from_min_size(min, size);
    let radius = (size.min_elem() / 2.0).min(f32::from(BOX_RADIUS));
    painter.rect_filled(box_rect, CornerRadius::from(radius), accent);
    let font = FontId::monospace(readout.font_size as f32 / ppp);
    painter.text(
        box_rect.center(),
        Align2::CENTER_CENTER,
        &readout.text,
        font,
        on_fill(tokens),
    );
}

/// The readout for the ruler-local `local` point (px), its font shrunk (down to measure's smallest)
/// so the box fits across the ruler: a box wider than a vertical ruler would be cut off by the
/// window edge.
fn fitted_readout(ruler: &Ruler, local: Vec2, font_size: f64) -> Option<Readout> {
    let (x, y) = (f64::from(local.x), f64::from(local.y));
    let readout = anchan_measure::readout(ruler, x, y, font_size).ok()?;
    let across = match ruler.orientation() {
        Orientation::Horizontal => readout.rect.height(),
        Orientation::Vertical => readout.rect.width(),
    };
    let room = f64::from(ruler.physical_thickness());
    if across <= room {
        return Some(readout);
    }
    let fit = (font_size * room / across)
        .floor()
        .max(anchan_measure::MIN_FONT_SIZE);
    anchan_measure::readout(ruler, x, y, fit).ok()
}

/// A ruler-local physical pixel rect as a rect in points, from the ruler's `origin`.
fn pixel_rect(origin: Pos2, r: PixelRect, ppp: f32) -> Rect {
    let min = origin + Vec2::new(r.x as f32, r.y as f32) / ppp;
    Rect::from_min_size(min, Vec2::new(r.width as f32, r.height as f32) / ppp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_measure_ruler_follows_the_window() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 40.0));
        let r = ruler(rect, true, 2.0);
        assert!(r.is_some());
        let r = r.unwrap();
        // At 2x a 300 x 20 point window is the 600 x 40 px ruler saved in the settings.
        assert_eq!(r.length(), 1200.0);
        assert_eq!(r.thickness(), 80.0);
        assert_eq!(r.physical_size(), (1200, 80));
        let half = Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 20.0));
        let r = ruler(half, true, 2.0).map(|r| (r.max_value(), r.physical_size()));
        assert_eq!(r, Some((600, (600, 40))));
        // A pointer 206 points along reads 412 px there.
        let r = ruler(half, true, 2.0).unwrap();
        let readout = fitted_readout(&r, Vec2::new(206.0, 10.0) * 2.0, 22.0).unwrap();
        assert_eq!(readout.value, 412);
        let tall = Rect::from_min_size(Pos2::ZERO, Vec2::new(40.0, 300.0));
        let v = ruler(tall, false, 1.0).map(|r| r.physical_size());
        assert_eq!(v, Some((40, 300)));
    }

    #[test]
    fn out_of_range_sizes_are_clamped_or_skipped() {
        // Thicker than measure allows: clamped, so the ruler still draws.
        let thick = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 256.0));
        assert_eq!(ruler(thick, true, 1.0).map(|r| r.thickness()), Some(200.0));
        // Shorter than measure allows, or a bad scale: only the background draws.
        let short = Rect::from_min_size(Pos2::ZERO, Vec2::new(16.0, 40.0));
        assert!(ruler(short, true, 1.0).is_none());
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 40.0));
        assert!(ruler(rect, true, 0.0).is_none());
    }

    #[test]
    fn the_readout_fits_across_a_vertical_ruler() {
        let tall = Rect::from_min_size(Pos2::ZERO, Vec2::new(40.0, 600.0));
        let r = ruler(tall, false, 1.0).unwrap();
        let unfit = anchan_measure::readout(&r, 20.0, 222.0, 11.0).unwrap();
        assert!(unfit.rect.width() > 40.0, "the plain box overflows");
        let fit = fitted_readout(&r, Vec2::new(20.0, 222.0), 11.0).unwrap();
        assert!(fit.rect.width() <= 40.0, "{fit:?}");
        assert!(fit.rect.x() >= 0.0, "{fit:?}");
        assert_eq!(fit.value, 222);
        // A horizontal ruler keeps the font asked for.
        let wide = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 40.0));
        let h = ruler(wide, true, 1.0).unwrap();
        let fit = fitted_readout(&h, Vec2::new(412.0, 20.0), 11.0).unwrap();
        assert_eq!(fit.font_size, 11.0);
    }

    #[test]
    fn pixel_rects_convert_to_points() {
        let r = PixelRect {
            x: 20,
            y: 4,
            width: 2,
            height: 10,
        };
        let got = pixel_rect(Pos2::new(10.0, 10.0), r, 2.0);
        assert_eq!(
            got,
            Rect::from_min_size(Pos2::new(20.0, 12.0), Vec2::new(1.0, 5.0))
        );
    }

    #[test]
    fn a_fresh_session_reads_the_paper_style() {
        let session = Session::new().unwrap();
        let tokens = Tokens::adwaita(
            anchan_ui_kit::Scheme::Light,
            anchan_ui_kit::tokens::ADWAITA_BLUE,
        );
        let style = Style::read(&session, &tokens);
        assert!(style.horizontal);
        assert_eq!(style.background, Color32::WHITE);
        assert_eq!(style.foreground, Color32::BLACK);
        assert_eq!(style.opacity, 0.85);
        assert_eq!(style.font_size, 11.0);
        assert!(style.readout);
    }
}
