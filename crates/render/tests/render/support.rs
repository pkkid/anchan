//! The fingerprint harness every render test uses, and the fixtures they share.
//!
//! A fingerprint is a PNG baseline in `tests/render/fingerprints/<name>.png`.
//! [`assert_fingerprint`] compares a rendered pixmap with it:
//!
//! - a pixel counts as changed when any channel moves by more than [`CHANNEL_TOLERANCE`];
//! - up to [`PIXEL_TOLERANCE`] of the pixels may change (glyph antialiasing can differ by a
//!   step between platforms); sizes must match exactly.
//!
//! On a mismatch the actual image and a diff (changed pixels in red over a faded baseline) are
//! saved under `<temp dir>/anchan-fingerprints/` and the failure names them. A missing baseline
//! fails. Run with `ANCHAN_UPDATE_FINGERPRINTS=1` to write the baselines instead, look at them,
//! and commit them so the change is reviewed as a PNG diff.
//!
//! `render` and `fs` share a layer, so render cannot depend on fs; this test-only helper writes
//! with `std::fs` instead (a sibling file, then a rename).

use std::path::{Path, PathBuf};

use anchan_core::{Color, ErrorCode, Point, RgbaImage};
use anchan_render::frame::Frame;
use anchan_render::{Item, Renderer, Scene};
use tiny_skia::Pixmap;

pub fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y).unwrap()
}

pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

/// The annotation red the shape and text tests draw in.
pub fn red() -> Color {
    rgba(230, 40, 50, 255)
}

/// The premultiplied pixel at `(x, y)`.
pub fn px(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let c = p.pixel(x, y).unwrap();
    [c.red(), c.green(), c.blue(), c.alpha()]
}

/// `items` over `source` in `frame`, with no crop, rotation or export crop.
pub fn scene<'a>(source: &'a RgbaImage, frame: &'a Frame<'a>, items: &'a [Item]) -> Scene<'a> {
    Scene {
        source,
        crop: None,
        rotation: 0,
        frame,
        export_crop: None,
        items,
    }
}

/// `items` over `source` with no frame, at `scale`.
pub fn render_items(source: &RgbaImage, items: &[Item], scale: f64) -> Pixmap {
    let frame = Frame::default();
    Renderer::new()
        .render_pixmap(&scene(source, &frame, items), scale)
        .unwrap()
}

/// The error code of a frameless 1x render of `items` that must fail.
pub fn render_error(source: &RgbaImage, items: &[Item]) -> ErrorCode {
    let frame = Frame::default();
    Renderer::new()
        .render_pixmap(&scene(source, &frame, items), 1.0)
        .unwrap_err()
        .code
}

/// Set to `1` to rewrite fingerprints instead of comparing against them.
pub const UPDATE_ENV: &str = "ANCHAN_UPDATE_FINGERPRINTS";
/// A channel may move by this much before its pixel counts as changed.
pub const CHANNEL_TOLERANCE: u8 = 4;
/// At most this fraction of pixels may change.
pub const PIXEL_TOLERANCE: f64 = 0.002;

/// How a render differs from its fingerprint.
#[derive(Debug, Clone, PartialEq)]
pub enum Mismatch {
    /// (baseline, actual) sizes.
    Size([u32; 2], [u32; 2]),
    /// `changed` of `total` pixels moved by more than [`CHANNEL_TOLERANCE`].
    Pixels { changed: usize, total: usize },
}

fn changed(a: &[u8], b: &[u8]) -> bool {
    a.iter()
        .zip(b)
        .any(|(x, y)| x.abs_diff(*y) > CHANNEL_TOLERANCE)
}

/// Compares two images with the stated tolerance.
pub fn compare(baseline: &Pixmap, actual: &Pixmap) -> Result<(), Mismatch> {
    let (bs, as_) = (
        [baseline.width(), baseline.height()],
        [actual.width(), actual.height()],
    );
    if bs != as_ {
        return Err(Mismatch::Size(bs, as_));
    }
    let changed = baseline
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.data().as_chunks::<4>().0)
        .filter(|(a, b)| changed(a.as_slice(), b.as_slice()))
        .count();
    let total = bs[0] as usize * bs[1] as usize;
    if changed as f64 <= total as f64 * PIXEL_TOLERANCE {
        Ok(())
    } else {
        Err(Mismatch::Pixels { changed, total })
    }
}

/// The changed pixels in red over a faded baseline, for looking at a failure.
pub fn diff_image(baseline: &Pixmap, actual: &Pixmap) -> Option<Pixmap> {
    let mut out = Pixmap::new(actual.width(), actual.height())?;
    let same_size = baseline.width() == actual.width() && baseline.height() == actual.height();
    for (i, px) in out.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = actual.data().get(i * 4..i * 4 + 4).unwrap_or(&[0; 4]);
        let b = if same_size {
            baseline.data().get(i * 4..i * 4 + 4).unwrap_or(&[0; 4])
        } else {
            &[0; 4]
        };
        if !same_size || changed(a, b) {
            px.copy_from_slice(&[255, 0, 0, 255]);
        } else {
            let grey = (a[0] as u16 + a[1] as u16 + a[2] as u16) / 3 / 4 + 191;
            px.copy_from_slice(&[grey as u8, grey as u8, grey as u8, 255]);
        }
    }
    Some(out)
}

/// The fingerprint folder, beside the test modules.
pub fn fingerprint_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/render/fingerprints")
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("no parent folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = path.with_extension(format!("png.tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Compares `image` with `dir/<name>.png`, or writes it when `update`.
pub fn check(dir: &Path, name: &str, image: &Pixmap, update: bool) -> Result<(), String> {
    let path = dir.join(format!("{name}.png"));
    if update {
        let bytes = image.encode_png().map_err(|e| e.to_string())?;
        return write(&path, &bytes);
    }
    let bytes = std::fs::read(&path).map_err(|e| {
        format!(
            "no fingerprint at {} ({e}); run with {UPDATE_ENV}=1 to create it",
            path.display()
        )
    })?;
    let baseline = Pixmap::decode_png(&bytes).map_err(|e| e.to_string())?;
    compare(&baseline, image).map_err(|mismatch| {
        let out = std::env::temp_dir().join("anchan-fingerprints");
        let actual = out.join(format!("{name}.png"));
        let diff = out.join(format!("{name}.diff.png"));
        let saved = image
            .encode_png()
            .map_err(|e| e.to_string())
            .and_then(|b| write(&actual, &b));
        if let Some(d) = diff_image(&baseline, image)
            && let Ok(b) = d.encode_png()
        {
            let _ = write(&diff, &b);
        }
        format!(
            "fingerprint {name} differs from {}: {mismatch:?}; actual: {} ({saved:?}), diff: {}; \
             run with {UPDATE_ENV}=1 to accept it",
            path.display(),
            actual.display(),
            diff.display()
        )
    })
}

/// Asserts that `image` matches the fingerprint `name`. See the module docs.
pub fn assert_fingerprint(name: &str, image: &Pixmap) {
    let update = std::env::var(UPDATE_ENV).is_ok_and(|v| v == "1");
    if let Err(e) = check(&fingerprint_dir(), name, image, update) {
        panic!("{e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(v: u8) -> Pixmap {
        let mut p = Pixmap::new(20, 50).unwrap();
        p.data_mut().fill(v);
        p
    }

    #[test]
    fn compare_allows_the_stated_tolerance() {
        let base = solid(100);
        assert_eq!(compare(&base, &solid(104)), Ok(()));
        let mut two = solid(100);
        two.data_mut()[..4].fill(200);
        two.data_mut()[4..8].fill(200);
        // 2 of 1000 pixels is within 0.2%; 3 is not.
        assert_eq!(compare(&base, &two), Ok(()));
        two.data_mut()[8..12].fill(200);
        assert_eq!(
            compare(&base, &two),
            Err(Mismatch::Pixels {
                changed: 3,
                total: 1000
            })
        );
        assert_eq!(
            compare(&base, &Pixmap::new(1, 1).unwrap()),
            Err(Mismatch::Size([20, 50], [1, 1]))
        );
    }

    #[test]
    fn needs_a_baseline_and_updates_it() {
        let dir = std::env::temp_dir().join(format!("anchan-m3.2-fp-{}", std::process::id()));
        let a = solid(10);
        let missing = check(&dir, "sheet", &a, false).unwrap_err();
        assert!(missing.contains(UPDATE_ENV), "{missing}");
        check(&dir, "sheet", &a, true).unwrap();
        check(&dir, "sheet", &a, false).unwrap();
        let differs = check(&dir, "sheet", &solid(200), false).unwrap_err();
        assert!(differs.contains("diff"), "{differs}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
