//! The stage's live preview of the Snap document: `snap.render` with `preview` (docs/commands.md,
//! snap; docs/architecture.md §6).
//!
//! A drag edits the document on every pointer move, and the stage shows each edit. A plain
//! `snap.render` draws the whole framed image and returns it as a PNG in base64; that is several
//! full passes over a multi-megapixel image per frame. The preview instead:
//!
//! - keeps the render's [`Base`] (frame, shadow, shot and border) while the screenshot, frame,
//!   crops, rotation, redacts and scale stay the same, so a drag redraws only the annotations;
//! - keeps the pixels here on the session, premultiplied as the GPU takes them, for the UI to
//!   read through [`crate::Session::snap_preview`], with no PNG or base64;
//! - says which rectangle changed since the last preview, so the UI uploads only that.
//!
//! The pixels are the premultiplied form of what `snap.render` and `snap.export` give at the
//! same scale: the same [`anchan_render::Renderer`] code draws them. A `draft` (the shape being
//! drawn) arrives here already added to a copy of the document, so it is drawn and diffed as
//! any annotation is.

use std::fmt;

use anchan_core::Error;
use anchan_core::geometry::PixelRect;
use anchan_doc::Document;
use anchan_render::pipeline::Base;
use anchan_render::{Item, Pixmap, Renderer, Scene};

use crate::output;

/// The last preview: premultiplied RGBA pixels and where the source lands in them.
#[derive(Clone)]
pub struct Preview {
    pixmap: Pixmap,
    scale: f64,
    transform: [f64; 6],
    changed: Option<PixelRect>,
    serial: u64,
}

impl fmt::Debug for Preview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Preview")
            .field("size", &(self.pixmap.width(), self.pixmap.height()))
            .field("scale", &self.scale)
            .field("changed", &self.changed)
            .finish_non_exhaustive()
    }
}

impl Preview {
    /// The width in pixels.
    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    /// The height in pixels.
    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    /// The pixels, row by row, as premultiplied RGBA.
    pub fn pixels(&self) -> &[u8] {
        self.pixmap.data()
    }

    /// Output pixels per document pixel.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Source pixels to preview pixels, as `snap.render`'s `transform`.
    pub fn transform(&self) -> [f64; 6] {
        self.transform
    }

    /// What changed since the preview before it, when that had the same size: `None` when
    /// all of it may have (a new size or the first preview); an empty rectangle when nothing
    /// did.
    pub fn changed(&self) -> Option<PixelRect> {
        self.changed
    }

    /// Counts previews on this session: [`Preview::changed`] is against the one numbered one
    /// less, so a caller that missed one uploads all of it.
    pub fn serial(&self) -> u64 {
        self.serial
    }
}

/// The session's preview state: a renderer to reuse, the base for the document it was made
/// from, and the last preview.
#[derive(Default)]
pub(crate) struct PreviewCache {
    renderer: Renderer,
    /// The base and the document it was drawn from. Holding the document keeps its source
    /// alive, so comparing source addresses is sound.
    base: Option<(Document, Base)>,
    /// The pixmap of the preview before the last, reused for the next one.
    spare: Option<Pixmap>,
    shown: Option<Preview>,
    /// The next preview's serial; never reset, so a cleared cache never repeats one.
    next_serial: u64,
}

impl fmt::Debug for PreviewCache {
    // The cache is not session state: it never changes what a command returns.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PreviewCache")
    }
}

impl PreviewCache {
    /// The last preview.
    pub(crate) fn shown(&self) -> Option<&Preview> {
        self.shown.as_ref()
    }

    /// Drops everything (no document open).
    pub(crate) fn clear(&mut self) {
        self.base = None;
        self.spare = None;
        self.shown = None;
    }

    /// Renders `doc` at `scale` into a new preview.
    pub(crate) fn render(&mut self, doc: &Document, scale: f64) -> Result<&Preview, Error> {
        let items = output::items(doc);
        let frame = output::frame(doc.frame());
        let crop = doc.crop();
        let scene = Scene {
            source: doc.source().image(),
            crop: crop.shot,
            rotation: doc.rotation().quarter_turns(),
            frame: &frame,
            export_crop: crop.image,
            items: &items,
        };
        let keep = self
            .base
            .as_ref()
            .is_some_and(|(old, base)| base.scale() == scale && same_base(old, doc, &items));
        if !keep {
            self.base = Some((doc.clone(), Renderer::base(&scene, scale)?));
        }
        let Some((_, base)) = &self.base else {
            return Err(Error::internal("the preview base is missing"));
        };
        let mut out = match self.spare.take() {
            Some(p) => p,
            None => Pixmap::new(1, 1).ok_or_else(|| Error::internal("no 1x1 pixmap"))?,
        };
        self.renderer.render_on(&mut out, base, &scene)?;
        let place = output::placement(doc, scale)?;
        let previous = self.shown.take();
        let serial = self.next_serial;
        self.next_serial = serial.wrapping_add(1);
        let changed = previous.as_ref().and_then(|p| changed(&p.pixmap, &out));
        self.spare = previous.map(|p| p.pixmap);
        Ok(self.shown.insert(Preview {
            pixmap: out,
            scale,
            transform: place.source_to_output,
            changed,
            serial,
        }))
    }
}

/// Whether `new` keeps the base drawn for `old`: the same screenshot (by address: edits share
/// it), frame, crops, rotation and redacts. `items` are `new`'s render items.
fn same_base(old: &Document, new: &Document, items: &[Item]) -> bool {
    std::ptr::eq(old.source().image(), new.source().image())
        && old.frame() == new.frame()
        && old.crop() == new.crop()
        && old.rotation() == new.rotation()
        && redacts(&output::items(old)).eq(redacts(items))
}

/// The redacts among `items`, which paint over the source before anything is drawn.
fn redacts(items: &[Item]) -> impl Iterator<Item = &Item> {
    items
        .iter()
        .filter(|i| matches!(i, Item::Hide(h) if h.mode == anchan_render::hide::Mode::Redact))
}

/// The bounding box of the pixels that differ between `old` and `new`, or `None` when their
/// sizes differ. An empty rectangle when they are the same.
fn changed(old: &Pixmap, new: &Pixmap) -> Option<PixelRect> {
    if (old.width(), old.height()) != (new.width(), new.height()) {
        return None;
    }
    let stride = new.width() as usize * 4;
    let rows = || {
        old.data()
            .chunks_exact(stride)
            .zip(new.data().chunks_exact(stride))
    };
    let Some(top) = rows().position(|(a, b)| a != b) else {
        return Some(PixelRect::default());
    };
    let bottom = rows().rposition(|(a, b)| a != b).unwrap_or(top);
    // Narrow each changed row in blocks (slice compares are fast even unoptimized), then to
    // the pixel inside the first and last differing block.
    const BLOCK: usize = 64;
    let (mut left, mut right) = (usize::MAX, 0usize);
    for (a, b) in rows().skip(top).take(bottom + 1 - top) {
        if a == b {
            continue;
        }
        let blocks = || a.chunks(BLOCK).zip(b.chunks(BLOCK)).enumerate();
        if let Some((i, (x, y))) = blocks().find(|(_, (x, y))| x != y) {
            let px = x
                .chunks(4)
                .zip(y.chunks(4))
                .position(|(p, q)| p != q)
                .unwrap_or(0);
            left = left.min(i * BLOCK / 4 + px);
        }
        if let Some((i, (x, y))) = blocks().rfind(|(_, (x, y))| x != y) {
            let px = x
                .chunks(4)
                .zip(y.chunks(4))
                .rposition(|(p, q)| p != q)
                .unwrap_or(0);
            right = right.max(i * BLOCK / 4 + px);
        }
    }
    Some(PixelRect {
        x: left as i32,
        y: top as i32,
        width: (right + 1 - left) as u32,
        height: (bottom + 1 - top) as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixmap(w: u32, h: u32) -> Pixmap {
        Pixmap::new(w, h).unwrap()
    }

    #[test]
    fn changed_finds_the_box_of_the_differing_pixels() {
        let old = pixmap(100, 50);
        let mut new = old.clone();
        assert_eq!(changed(&old, &new), Some(PixelRect::default()));
        let set = |p: &mut Pixmap, x: usize, y: usize| p.data_mut()[(y * 100 + x) * 4] = 9;
        set(&mut new, 17, 3);
        set(&mut new, 80, 40);
        set(&mut new, 5, 20);
        assert_eq!(
            changed(&old, &new),
            Some(PixelRect {
                x: 5,
                y: 3,
                width: 76,
                height: 38
            })
        );
        assert_eq!(changed(&old, &pixmap(10, 10)), None);
    }
}
