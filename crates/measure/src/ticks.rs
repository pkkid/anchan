//! Tick marks and value labels.
//!
//! A tick sits at every whole value from 0 to the ruler's [`Ruler::max_value`] that is a
//! multiple of [`SHORT_EVERY`]: long on multiples of [`LONG_EVERY`], medium on multiples of
//! [`MEDIUM_EVERY`], short otherwise. Each tick is drawn on both long edges, reaching in from
//! the edge by a share of the thickness ([`TickKind::depth`]), one [`Ruler::line_width`]
//! wide, on the physical pixel that [`Ruler::snap`] picks.
//!
//! A label sits on every multiple of [`LABEL_EVERY`] above 0, centered on its tick along the
//! length and centered across the thickness, upright on both orientations. Its box is sized
//! from the font size with a fixed digit advance ([`DIGIT_ADVANCE`]), since the ruler font
//! uses tabular digits. A label whose box would cross either end is left out.

use shade_core::{PixelRect, Rect, ValueError};

use crate::{MAX_FONT_SIZE, MIN_FONT_SIZE, Orientation, Ruler, bounded, to_u32};

/// Spacing of every tick, in logical pixels.
pub const SHORT_EVERY: u32 = 2;
/// Spacing of medium ticks, in logical pixels.
pub const MEDIUM_EVERY: u32 = 10;
/// Spacing of long ticks, in logical pixels.
pub const LONG_EVERY: u32 = 50;
/// Spacing of labels, in logical pixels.
pub const LABEL_EVERY: u32 = 100;
/// The width of one digit as a share of the font size.
pub const DIGIT_ADVANCE: f64 = 0.6;
/// The height of a label box as a share of the font size.
pub const LINE_HEIGHT: f64 = 1.2;

/// The three tick lengths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TickKind {
    /// Every [`SHORT_EVERY`] px.
    Short,
    /// Every [`MEDIUM_EVERY`] px.
    Medium,
    /// Every [`LONG_EVERY`] px.
    Long,
}

impl TickKind {
    /// The tick at a whole logical value, if there is one.
    pub fn at(value: u32) -> Option<TickKind> {
        if value.is_multiple_of(LONG_EVERY) {
            Some(TickKind::Long)
        } else if value.is_multiple_of(MEDIUM_EVERY) {
            Some(TickKind::Medium)
        } else if value.is_multiple_of(SHORT_EVERY) {
            Some(TickKind::Short)
        } else {
            None
        }
    }

    /// How far the tick reaches in from its edge, as a share of the thickness. At the default
    /// 40 px thickness that is 4, 7 and 10 px.
    pub fn depth(self) -> f64 {
        match self {
            TickKind::Short => 0.1,
            TickKind::Medium => 0.175,
            TickKind::Long => 0.25,
        }
    }
}

/// Which long edge a tick hangs from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edge {
    /// The top edge of a horizontal ruler, the left edge of a vertical one.
    Start,
    /// The bottom edge of a horizontal ruler, the right edge of a vertical one.
    End,
}

/// One tick mark on one edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tick {
    /// The logical value the tick marks.
    pub value: u32,
    /// Short, medium or long.
    pub kind: TickKind,
    /// The edge it hangs from.
    pub edge: Edge,
    /// Where to fill it, in ruler-local physical pixels.
    pub rect: PixelRect,
}

/// One value label.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// The logical value the label shows.
    pub value: u32,
    /// The text to draw.
    pub text: String,
    /// The label box in ruler-local physical pixels; draw the text centered in it.
    pub rect: Rect,
    /// The font size in physical pixels.
    pub font_size: f64,
}

/// Every tick and label of a ruler.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TickLayout {
    /// Ticks in value order, the start edge before the end edge for each value.
    pub ticks: Vec<Tick>,
    /// Labels in value order.
    pub labels: Vec<Label>,
}

impl TickLayout {
    /// The ticks on one edge.
    pub fn on(&self, edge: Edge) -> impl Iterator<Item = &Tick> {
        self.ticks.iter().filter(move |t| t.edge == edge)
    }
}

/// The physical `(width, height)` of an upright text box for `text` at a logical font size.
pub(crate) fn text_box(ruler: &Ruler, text: &str, font_size: f64) -> (f64, f64) {
    let px = font_size * ruler.scale().get();
    let chars = text.chars().count() as f64;
    (chars * DIGIT_ADVANCE * px, LINE_HEIGHT * px)
}

/// Lays out the ticks and labels of `ruler` with labels at `font_size` logical pixels.
///
/// Fails with [`ValueError`] when the font size is not finite or outside
/// [`MIN_FONT_SIZE`]..=[`MAX_FONT_SIZE`].
pub fn layout(ruler: &Ruler, font_size: f64) -> Result<TickLayout, ValueError> {
    let font_size = bounded(font_size, MIN_FONT_SIZE, MAX_FONT_SIZE)?;
    let thickness = ruler.physical_thickness();
    let width = ruler.line_width();
    let max = ruler.max_value();

    let count = (max / SHORT_EVERY + 1) as usize;
    let mut ticks = Vec::with_capacity(count * 2);
    for value in (0..=max).step_by(SHORT_EVERY as usize) {
        let Some(kind) = TickKind::at(value) else {
            continue;
        };
        let along = ruler.snap(f64::from(value));
        let depth = to_u32((f64::from(thickness) * kind.depth()).round()).clamp(1, thickness);
        let rect = ruler.pixel_rect(along, 0, width, depth);
        ticks.push(Tick {
            value,
            kind,
            edge: Edge::Start,
            rect,
        });
        let rect = ruler.pixel_rect(along, thickness - depth, width, depth);
        ticks.push(Tick {
            value,
            kind,
            edge: Edge::End,
            rect,
        });
    }

    let length = f64::from(ruler.physical_length());
    let across_len = f64::from(thickness);
    let mut labels = Vec::new();
    for value in (LABEL_EVERY..=max).step_by(LABEL_EVERY as usize) {
        let text = value.to_string();
        let (w, h) = text_box(ruler, &text, font_size);
        let center = f64::from(ruler.snap(f64::from(value))) + f64::from(width) / 2.0;
        let (along_len, across) = match ruler.orientation() {
            Orientation::Horizontal => (w, h),
            Orientation::Vertical => (h, w),
        };
        let start = center - along_len / 2.0;
        if start < 0.0 || start + along_len > length {
            continue;
        }
        // Text stays upright, so on a vertical ruler its width runs across the thickness.
        let (x, y, bw, bh) = ruler.turn(start, (across_len - across) / 2.0, along_len, across);
        let rect = Rect::new(x, y, bw, bh)?;
        labels.push(Label {
            value,
            text,
            rect,
            font_size: font_size * ruler.scale().get(),
        });
    }

    Ok(TickLayout { ticks, labels })
}
