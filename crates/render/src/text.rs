//! Text shaping and raster for annotations and badges, on `cosmic-text` (shaping, line breaking,
//! bidi and fallback) and `swash` (glyph raster).
//!
//! Only the bundled faces in [`crate::fonts`] are loaded, never system fonts, so the same text
//! gives the same pixels on every machine. A family name picks Adwaita Mono when it names a
//! monospace face and Adwaita Sans otherwise (empty or unknown names included). Bold sets the
//! variable font's `wght` to 700; italic slants the upright face, because no italic file is
//! bundled.
//!
//! [`TextEngine::layout`] breaks text into lines (on `\n`, and on word boundaries when a width is
//! given) and measures it. [`TextEngine::draw`] blends the laid out glyphs onto a `tiny-skia`
//! pixmap with the top-left of the text box at a point. Each line is aligned inside the box,
//! which is the given width or, without one, the widest line.

use std::sync::Arc;

use cosmic_text::fontdb::{Database, Source};
use cosmic_text::{
    Attrs, Buffer, Family as CtFamily, FontSystem, Metrics, Shaping, Style, SwashCache,
    SwashContent, Weight, Wrap,
};
use shade_core::{Color, Error};
use tiny_skia::{PixmapMut, PremultipliedColorU8};

use crate::fonts;

/// The smallest and largest font size, in pixels.
pub const SIZE_RANGE: (f32, f32) = (1.0, 2048.0);

/// The default line height, as a multiple of the font size.
pub const DEFAULT_LINE_HEIGHT: f32 = 1.25;

/// A bundled face.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Family {
    /// Adwaita Sans, the default.
    #[default]
    Sans,
    /// Adwaita Mono.
    Mono,
}

impl Family {
    /// The bundled face for a family name. Names a monospace face ("Adwaita Mono",
    /// "monospace", "mono", any case) picks [`Family::Mono`]; anything else, empty included,
    /// picks [`Family::Sans`].
    pub fn from_name(name: &str) -> Family {
        let name = name.trim().to_ascii_lowercase();
        if name == "mono" || name == "monospace" || name == fonts::MONO_FAMILY.to_ascii_lowercase()
        {
            Family::Mono
        } else {
            Family::Sans
        }
    }

    fn name(self) -> &'static str {
        match self {
            Family::Sans => fonts::SANS_FAMILY,
            Family::Mono => fonts::MONO_FAMILY,
        }
    }
}

/// Horizontal alignment of each line inside the text box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    /// Flush left.
    #[default]
    Left,
    /// Centered.
    Center,
    /// Flush right.
    Right,
}

/// How text is set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// The face.
    pub family: Family,
    /// Font size in pixels, within [`SIZE_RANGE`].
    pub size: f32,
    /// Bold weight (700) instead of regular (400).
    pub bold: bool,
    /// Slanted.
    pub italic: bool,
    /// Alignment of each line.
    pub align: Align,
    /// Text color.
    pub color: Color,
    /// Line height as a multiple of `size`, `1.0..=4.0`.
    pub line_height: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            family: Family::Sans,
            size: 16.0,
            bold: false,
            italic: false,
            align: Align::Left,
            color: Color::BLACK,
            line_height: DEFAULT_LINE_HEIGHT,
        }
    }
}

/// Text broken into lines and measured, ready to [`TextEngine::draw`].
#[derive(Debug)]
pub struct TextLayout {
    buffer: Buffer,
    style: TextStyle,
    width: f32,
    height: f32,
    lines: usize,
}

impl TextLayout {
    /// Width of the text box: the wrap width when one was given, else the widest line.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Height of the text box: the line count times the line height.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// The number of laid out lines, after wrapping.
    pub fn lines(&self) -> usize {
        self.lines
    }
}

/// Shapes and draws text with the bundled fonts. Holds the font set and a glyph cache, so make
/// one and reuse it.
pub struct TextEngine {
    fonts: FontSystem,
    glyphs: SwashCache,
}

impl std::fmt::Debug for TextEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TextEngine")
    }
}

impl Default for TextEngine {
    fn default() -> Self {
        TextEngine::new()
    }
}

impl TextEngine {
    /// An engine with only the bundled fonts loaded and a fixed locale, so shaping never
    /// depends on the machine.
    pub fn new() -> TextEngine {
        let mut db = Database::new();
        for (_, data) in fonts::ALL {
            db.load_font_source(Source::Binary(Arc::new(*data)));
        }
        db.set_sans_serif_family(fonts::SANS_FAMILY);
        db.set_monospace_family(fonts::MONO_FAMILY);
        TextEngine {
            fonts: FontSystem::new_with_locale_and_db("en-US".into(), db),
            glyphs: SwashCache::new(),
        }
    }

    /// Lays out `text`, wrapping at `max_width` pixels when given. Fails with `bad_params` when
    /// the size, line height or width is not finite or out of range.
    pub fn layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: Option<f32>,
    ) -> Result<TextLayout, Error> {
        check(style, max_width)?;
        let metrics = Metrics::new(style.size, style.size * style.line_height);
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_size(max_width, None);
        let attrs = Attrs::new()
            .family(CtFamily::Name(style.family.name()))
            .weight(if style.bold {
                Weight::BOLD
            } else {
                Weight::NORMAL
            })
            .style(if style.italic {
                Style::Italic
            } else {
                Style::Normal
            });
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);

        let mut widest = 0.0f32;
        let mut lines = 0usize;
        let mut bottom = 0.0f32;
        for run in buffer.layout_runs() {
            widest = widest.max(run.line_w);
            lines += 1;
            bottom = bottom.max(run.line_top + run.line_height);
        }
        Ok(TextLayout {
            width: max_width.unwrap_or(widest.ceil()),
            height: bottom.ceil(),
            lines,
            buffer,
            style: *style,
        })
    }

    /// Blends `layout` onto `pixmap` (source-over) with the top-left of its text box at
    /// `(x, y)`. Glyphs outside the pixmap are clipped.
    pub fn draw(&mut self, pixmap: &mut PixmapMut<'_>, layout: &TextLayout, x: f32, y: f32) {
        let [r, g, b, a] = layout.style.color.to_rgba8();
        let (width, height) = (pixmap.width() as i64, pixmap.height() as i64);
        let pixels = pixmap.pixels_mut();
        for run in layout.buffer.layout_runs() {
            let slack = (layout.width - run.line_w).max(0.0);
            let dx = match layout.style.align {
                Align::Left => 0.0,
                Align::Center => slack / 2.0,
                Align::Right => slack,
            };
            for glyph in run.glyphs {
                let physical = glyph.physical((x + dx, y + run.line_y), 1.0);
                let Some(image) = self.glyphs.get_image(&mut self.fonts, physical.cache_key) else {
                    continue;
                };
                let left = i64::from(physical.x) + i64::from(image.placement.left);
                let top = i64::from(physical.y) - i64::from(image.placement.top);
                let (w, h) = (
                    i64::from(image.placement.width),
                    i64::from(image.placement.height),
                );
                for gy in 0..h {
                    let py = top + gy;
                    if py < 0 || py >= height {
                        continue;
                    }
                    for gx in 0..w {
                        let px = left + gx;
                        if px < 0 || px >= width {
                            continue;
                        }
                        let i = (gy * w + gx) as usize;
                        let src = match image.content {
                            SwashContent::Mask => match image.data.get(i) {
                                Some(&c) => [r, g, b, mul(a, c)],
                                None => continue,
                            },
                            SwashContent::SubpixelMask | SwashContent::Color => {
                                match image.data.get(i * 4..i * 4 + 4) {
                                    Some(&[cr, cg, cb, ca])
                                        if image.content == SwashContent::Color =>
                                    {
                                        [cr, cg, cb, mul(a, ca)]
                                    }
                                    Some(&[cr, cg, cb, _]) => [r, g, b, mul(a, cr.max(cg).max(cb))],
                                    _ => continue,
                                }
                            }
                        };
                        if let Some(dst) = pixels.get_mut((py * width + px) as usize) {
                            *dst = over(src, *dst);
                        }
                    }
                }
            }
        }
    }
}

fn check(style: &TextStyle, max_width: Option<f32>) -> Result<(), Error> {
    let (lo, hi) = SIZE_RANGE;
    if !(style.size.is_finite() && (lo..=hi).contains(&style.size)) {
        return Err(Error::bad_params(format!(
            "font size must be {lo} to {hi} px, got {}",
            style.size
        )));
    }
    if !(style.line_height.is_finite() && (1.0..=4.0).contains(&style.line_height)) {
        return Err(Error::bad_params(format!(
            "line height must be 1 to 4 times the size, got {}",
            style.line_height
        )));
    }
    if let Some(w) = max_width
        && !(w.is_finite() && w > 0.0)
    {
        return Err(Error::bad_params(format!(
            "wrap width must be a positive number of px, got {w}"
        )));
    }
    Ok(())
}

/// `a * b / 255`, rounded.
fn mul(a: u8, b: u8) -> u8 {
    ((u16::from(a) * u16::from(b) + 127) / 255) as u8
}

/// Straight-alpha `src` over premultiplied `dst`.
fn over(src: [u8; 4], dst: PremultipliedColorU8) -> PremultipliedColorU8 {
    let [r, g, b, a] = src;
    if a == 0 {
        return dst;
    }
    let inv = 255 - a;
    let blend = |s: u8, d: u8| mul(s, a).saturating_add(mul(d, inv));
    let out_a = a.saturating_add(mul(dst.alpha(), inv));
    let (or, og, ob) = (
        blend(r, dst.red()).min(out_a),
        blend(g, dst.green()).min(out_a),
        blend(b, dst.blue()).min(out_a),
    );
    PremultipliedColorU8::from_rgba(or, og, ob, out_a).unwrap_or(dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_names_pick_a_bundled_face() {
        assert_eq!(Family::from_name(""), Family::Sans);
        assert_eq!(Family::from_name("Adwaita Sans"), Family::Sans);
        assert_eq!(Family::from_name("Comic Sans MS"), Family::Sans);
        assert_eq!(Family::from_name("Adwaita Mono"), Family::Mono);
        assert_eq!(Family::from_name(" MONOSPACE "), Family::Mono);
    }

    #[test]
    fn over_blends_premultiplied() {
        let clear = PremultipliedColorU8::TRANSPARENT;
        let red = over([255, 0, 0, 255], clear);
        assert_eq!((red.red(), red.alpha()), (255, 255));
        let half = over([0, 0, 255, 128], red);
        assert_eq!(half.alpha(), 255);
        assert_eq!((half.red(), half.blue()), (127, 128));
        assert_eq!(over([9, 9, 9, 0], red), red);
    }
}
