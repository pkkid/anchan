//! Headless UI tests: run frames of any `FnMut(&mut egui::Ui)` with no window, find widgets by
//! their accessible label, click, type and press keys, and compare rendered frames against PNG
//! baselines.
//!
//! [`TestUi`] wraps an `egui_kittest` harness with the tokens and fonts applied. [`raster`]
//! draws a frame on the CPU, so no GPU or display is needed. [`assert_snapshot!`] compares it
//! with `tests/<crate folder>/snapshots/<name>.png`; run with `SHADE_UPDATE_SNAPSHOTS=1` to
//! write the baseline instead, which then shows up as a diff to review.

pub mod raster;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use egui::{Key, Modifiers, TexturesDelta, Vec2};
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, Node, TestRenderer};
use tiny_skia::Pixmap;

pub use raster::{RasterError, Textures, rasterize};

use crate::tokens::{Tokens, apply};

/// Set to `1` to rewrite snapshot baselines instead of comparing against them.
pub const UPDATE_ENV: &str = "SHADE_UPDATE_SNAPSHOTS";

/// A channel may differ by this much before a pixel counts as changed.
pub const CHANNEL_TOLERANCE: u8 = 3;

/// At most this fraction of pixels may change before a snapshot fails.
pub const PIXEL_TOLERANCE: f64 = 0.001;

/// What went wrong in a headless test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestError {
    /// No widget has this accessible label.
    NotFound(String),
    /// The UI kept asking for frames.
    NeverSettled(String),
    /// The frame could not be rasterized.
    Raster(RasterError),
}

impl std::fmt::Display for TestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TestError::NotFound(label) => write!(f, "no widget labelled {label:?}"),
            TestError::NeverSettled(why) => write!(f, "the UI never settled: {why}"),
            TestError::Raster(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for TestError {}

/// Hands each frame's texture uploads to the shared [`Textures`].
struct Capture(Rc<RefCell<Textures>>);

impl TestRenderer for Capture {
    fn handle_delta(&mut self, delta: &mut TexturesDelta) {
        self.0.borrow_mut().apply(delta);
        delta.clear();
    }
}

/// A UI under test: a closure run frame by frame with no window.
pub struct TestUi<'a> {
    harness: Harness<'a>,
    textures: Rc<RefCell<Textures>>,
    tokens: Tokens,
}

impl<'a> TestUi<'a> {
    /// A `size` point window showing `app`, styled by `tokens`, run until it settles.
    pub fn new(
        tokens: Tokens,
        size: Vec2,
        app: impl FnMut(&mut egui::Ui) + 'a,
    ) -> Result<TestUi<'a>, TestError> {
        let textures = Rc::new(RefCell::new(Textures::default()));
        let harness = Harness::builder()
            .with_size(size)
            .with_pixels_per_point(1.0)
            .with_theme(tokens.scheme.theme())
            .with_context_setup(move |ctx| apply(ctx, &tokens))
            .renderer(Capture(Rc::clone(&textures)))
            .build_ui(app);
        let mut ui = TestUi {
            harness,
            textures,
            tokens,
        };
        ui.run()?;
        Ok(ui)
    }

    /// The tokens the UI was styled with.
    pub fn tokens(&self) -> &Tokens {
        &self.tokens
    }

    /// Runs frames until the UI stops asking for more.
    pub fn run(&mut self) -> Result<(), TestError> {
        self.harness
            .try_run()
            .map(|_| ())
            .map_err(|e| TestError::NeverSettled(e.to_string()))
    }

    /// Runs exactly one frame.
    pub fn step(&mut self) {
        self.harness.step();
    }

    /// The underlying harness, for queries this wrapper does not cover.
    pub fn harness(&mut self) -> &mut Harness<'a> {
        &mut self.harness
    }

    /// The widget with this exact accessible label.
    pub fn get<'s>(&'s self, label: &'s str) -> Result<Node<'s>, TestError> {
        self.harness
            .query_by_label(label)
            .ok_or_else(|| TestError::NotFound(label.to_string()))
    }

    /// True when some widget has this exact accessible label.
    pub fn has(&self, label: &str) -> bool {
        self.harness.query_by_label(label).is_some()
    }

    /// Clicks the widget labelled `label` and runs until the UI settles.
    pub fn click(&mut self, label: &str) -> Result<(), TestError> {
        self.get(label)?.click();
        self.run()
    }

    /// Focuses the widget labelled `label`, types `text` into it and runs.
    pub fn type_text(&mut self, label: &str, text: &str) -> Result<(), TestError> {
        let node = self.get(label)?;
        node.focus();
        node.type_text(text);
        self.run()
    }

    /// Presses and releases `key` with `modifiers`, then runs.
    pub fn press_key(&mut self, modifiers: Modifiers, key: Key) -> Result<(), TestError> {
        self.harness.key_press_modifiers(modifiers, key);
        self.run()
    }

    /// The last frame, drawn on the CPU over the window background.
    pub fn render(&mut self) -> Result<Pixmap, TestError> {
        let background = self.tokens.colors.window_bg;
        self.render_over(background)
    }

    /// The last frame, drawn on the CPU over `background`. A transparent background shows a
    /// window's shape, such as its rounded corners.
    pub fn render_over(&mut self, background: egui::Color32) -> Result<Pixmap, TestError> {
        let output = self.harness.output();
        let ppp = output.pixels_per_point;
        let shapes = output.shapes.clone();
        let rect = self.harness.ctx.content_rect();
        let size = [
            (rect.width() * ppp).round() as u32,
            (rect.height() * ppp).round() as u32,
        ];
        let primitives = self.harness.ctx.tessellate(shapes, ppp);
        let textures = self.textures.borrow();
        rasterize(&primitives, &textures, size, ppp, background).map_err(TestError::Raster)
    }
}

/// How a snapshot differs from its baseline.
#[derive(Debug, Clone, PartialEq)]
pub enum Mismatch {
    /// The images are different sizes: (baseline, actual).
    Size([u32; 2], [u32; 2]),
    /// `changed` of `total` pixels differ by more than [`CHANNEL_TOLERANCE`].
    Pixels { changed: usize, total: usize },
}

/// Compares two images with the default tolerance. `Ok` when they match.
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
        .filter(|(a, b)| {
            a.iter()
                .zip(b.iter())
                .any(|(x, y)| x.abs_diff(*y) > CHANNEL_TOLERANCE)
        })
        .count();
    let total = (bs[0] as usize) * (bs[1] as usize);
    if (changed as f64) <= (total as f64) * PIXEL_TOLERANCE {
        Ok(())
    } else {
        Err(Mismatch::Pixels { changed, total })
    }
}

/// Compares `image` with `dir/<name>.png`, or writes it there (atomically) when [`UPDATE_ENV`]
/// is `1`. A missing baseline fails unless updating, so a forgotten file never passes
/// silently. On a mismatch the actual image is saved under the system temp folder
/// (`shade-snapshots/<name>.png`) and the error names it.
pub fn check_snapshot(dir: &Path, name: &str, image: &Pixmap) -> Result<(), String> {
    let update = std::env::var(UPDATE_ENV).is_ok_and(|v| v == "1");
    snapshot(dir, name, image, update)
}

/// [`check_snapshot`] with the update choice made by the caller.
fn snapshot(dir: &Path, name: &str, image: &Pixmap, update: bool) -> Result<(), String> {
    let path = dir.join(format!("{name}.png"));
    let current = shade_fs::version(&path).map_err(|e| e.to_string())?;
    if update {
        let bytes = image.encode_png().map_err(|e| e.to_string())?;
        shade_fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        shade_fs::write(&path, &bytes, &current).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if current == shade_fs::Version::Absent {
        return Err(format!(
            "no baseline at {}; run with {UPDATE_ENV}=1 to create it",
            path.display()
        ));
    }
    let baseline = shade_fs::read(&path).map_err(|e| e.to_string())?;
    let baseline = Pixmap::decode_png(&baseline.bytes).map_err(|e| e.to_string())?;
    match compare(&baseline, image) {
        Ok(()) => Ok(()),
        Err(mismatch) => {
            let saved = save_failure(name, image);
            Err(format!(
                "snapshot {name} differs from {}: {mismatch:?}; actual image: {saved}; \
                 run with {UPDATE_ENV}=1 to accept it",
                path.display()
            ))
        }
    }
}

/// Saves a failed snapshot for inspection and says where.
fn save_failure(name: &str, image: &Pixmap) -> String {
    let dir: PathBuf = std::env::temp_dir().join("shade-snapshots");
    let path = dir.join(format!("{name}.png"));
    let saved = image
        .encode_png()
        .map_err(|e| e.to_string())
        .and_then(|bytes| {
            shade_fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let current = shade_fs::version(&path).map_err(|e| e.to_string())?;
            shade_fs::write(&path, &bytes, &current).map_err(|e| e.to_string())
        });
    match saved {
        Ok(_) => path.display().to_string(),
        Err(e) => format!("not saved ({e})"),
    }
}

/// Where a crate keeps its snapshot baselines: `tests/<crate folder>/snapshots/`, beside its
/// integration test modules (docs/architecture.md §10).
pub fn snapshot_dir(manifest_dir: &Path) -> PathBuf {
    let folder = manifest_dir.file_name().unwrap_or_default();
    manifest_dir.join("tests").join(folder).join("snapshots")
}

/// Asserts that an image matches `tests/<crate folder>/snapshots/<name>.png` in the calling
/// crate. See [`check_snapshot`].
#[macro_export]
macro_rules! assert_snapshot {
    ($name:expr, $image:expr) => {
        if let Err(e) = $crate::testing::check_snapshot(
            &$crate::testing::snapshot_dir(::std::path::Path::new(env!("CARGO_MANIFEST_DIR"))),
            $name,
            $image,
        ) {
            panic!("{e}");
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scheme;
    use crate::tokens::ADWAITA_BLUE;

    fn tokens() -> Tokens {
        Tokens::adwaita(Scheme::Dark, ADWAITA_BLUE)
    }

    #[test]
    fn finds_a_button_by_label_and_clicks_it() {
        let clicks = Rc::new(RefCell::new(0));
        let seen = Rc::clone(&clicks);
        let mut ui = TestUi::new(tokens(), Vec2::new(200.0, 100.0), move |ui| {
            if ui.button("Copy").clicked() {
                *seen.borrow_mut() += 1;
            }
            ui.label(format!("Copied {}", seen.borrow()));
        })
        .unwrap();
        assert!(ui.has("Copied 0"));
        ui.click("Copy").unwrap();
        assert_eq!(*clicks.borrow(), 1);
        assert!(ui.has("Copied 1"));
        assert_eq!(ui.click("Paste"), Err(TestError::NotFound("Paste".into())));
    }

    #[test]
    fn types_text_and_presses_keys() {
        let text = Rc::new(RefCell::new(String::new()));
        let enters = Rc::new(RefCell::new(0));
        let (t, e) = (Rc::clone(&text), Rc::clone(&enters));
        let mut ui = TestUi::new(tokens(), Vec2::new(240.0, 100.0), move |ui| {
            let label = ui.label("Hex");
            ui.text_edit_singleline(&mut *t.borrow_mut())
                .labelled_by(label.id);
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                *e.borrow_mut() += 1;
            }
        })
        .unwrap();
        ui.type_text("Hex", "#3584e4").unwrap();
        assert_eq!(*text.borrow(), "#3584e4");
        ui.press_key(Modifiers::NONE, Key::Enter).unwrap();
        assert_eq!(*enters.borrow(), 1);
    }

    #[test]
    fn renders_the_window_background() {
        let t = tokens();
        let mut ui = TestUi::new(t, Vec2::new(40.0, 30.0), |_| {}).unwrap();
        let image = ui.render().unwrap();
        assert_eq!((image.width(), image.height()), (40, 30));
        let bg = t.colors.window_bg.to_array();
        let px = image.pixel(20, 15).unwrap();
        assert_eq!([px.red(), px.green(), px.blue(), px.alpha()], bg);
    }

    #[test]
    fn renders_a_texture_freed_in_the_same_frame() {
        let t = tokens();
        let mut ui = TestUi::new(t, Vec2::new(40.0, 40.0), move |ui| {
            // The handle drops at the end of the frame, which frees the texture.
            let image = egui::ColorImage::new([1, 1], vec![t.colors.accent_bg]);
            let handle = ui.ctx().load_texture("swatch", image, Default::default());
            ui.image((handle.id(), Vec2::splat(20.0)));
        })
        .unwrap();
        let image = ui.render().unwrap();
        let px = image.pixel(15, 15).unwrap();
        assert_eq!(
            [px.red(), px.green(), px.blue(), px.alpha()],
            t.colors.accent_bg.to_array()
        );
    }

    #[test]
    fn png_round_trips() {
        let mut ui = TestUi::new(tokens(), Vec2::new(80.0, 40.0), |ui| {
            let _ = ui.button("Ok");
        })
        .unwrap();
        let image = ui.render().unwrap();
        let back = Pixmap::decode_png(&image.encode_png().unwrap()).unwrap();
        assert_eq!(compare(&image, &back), Ok(()));
    }

    fn solid(w: u32, h: u32, v: u8) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        p.data_mut().fill(v);
        p
    }

    #[test]
    fn compare_allows_a_small_tolerance() {
        let base = solid(100, 100, 200);
        let mut near = base.clone();
        near.data_mut()[0] = 200 + CHANNEL_TOLERANCE;
        assert_eq!(compare(&base, &near), Ok(()));
        let mut far = base.clone();
        // Ten changed pixels of 10 000 is exactly 0.1%, which still passes.
        for i in 0..10 {
            far.data_mut()[i * 4] = 0;
        }
        assert_eq!(compare(&base, &far), Ok(()));
        far.data_mut()[10 * 4] = 0;
        assert_eq!(
            compare(&base, &far),
            Err(Mismatch::Pixels {
                changed: 11,
                total: 10_000
            })
        );
        assert_eq!(
            compare(&base, &solid(100, 99, 200)),
            Err(Mismatch::Size([100, 100], [100, 99]))
        );
    }

    #[test]
    fn snapshots_live_beside_the_test_modules() {
        let dir = snapshot_dir(Path::new("/src/crates/ui-kit"));
        assert_eq!(dir, Path::new("/src/crates/ui-kit/tests/ui-kit/snapshots"));
    }

    #[test]
    fn snapshot_needs_a_baseline_and_updates_it() {
        let dir = std::env::temp_dir().join(format!("shade-m2.1-snap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = solid(8, 8, 255);
        let missing = snapshot(&dir, "sheet", &a, false).unwrap_err();
        assert!(missing.contains("no baseline"), "{missing}");
        snapshot(&dir, "sheet", &a, true).unwrap();
        snapshot(&dir, "sheet", &a, false).unwrap();
        let b = solid(8, 8, 0);
        let differs = snapshot(&dir, "sheet", &b, false).unwrap_err();
        assert!(differs.contains("differs"), "{differs}");
        snapshot(&dir, "sheet", &b, true).unwrap();
        snapshot(&dir, "sheet", &b, false).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
