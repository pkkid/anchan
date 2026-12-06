//! The eyedropper's frozen screen (docs/commands.md, pick, Loupe).
//!
//! `pick.loupe.open` captures the whole desktop once, without interaction, and holds it here
//! in the session with the monitor layout, so the UI can show the pixels of the monitor its
//! window is on (`MonitorLayout::pixel_rect`). The UI draws the loupe from [`Session::loupe`](crate::Session::loupe) and sends
//! `pick.loupe.commit` with the pixel the user chose. A multi-pick (`add`) collects colors
//! here until `pick.loupe.finish` saves them or `pick.loupe.cancel` drops them, so a cancelled
//! loupe changes nothing.

use anchan_core::{Color, Error, ScaleFactor};
use anchan_platform::{MonitorLayout, RgbaImage, Screenshot};

/// The most colors one multi-pick collects.
pub const MAX_PICKS: usize = 64;

/// An open loupe: the frozen screenshot and the colors a multi-pick has collected so far.
#[derive(Debug, Clone, PartialEq)]
pub struct Loupe {
    image: RgbaImage,
    scale: ScaleFactor,
    monitors: MonitorLayout,
    picks: Vec<Color>,
}

impl Loupe {
    /// A loupe over a fresh screenshot of the monitors in `monitors`, with no picks.
    pub(crate) fn new(shot: Screenshot, monitors: MonitorLayout) -> Loupe {
        Loupe {
            image: shot.image,
            scale: shot.scale,
            monitors,
            picks: Vec::new(),
        }
    }

    /// The monitors the frozen screen shows; empty when unknown (then it is one monitor).
    pub fn monitors(&self) -> &MonitorLayout {
        &self.monitors
    }

    /// The frozen screen (every monitor), in physical pixels.
    pub fn image(&self) -> &RgbaImage {
        &self.image
    }

    /// Physical pixels per logical pixel on the captured screen.
    pub fn scale(&self) -> ScaleFactor {
        self.scale
    }

    /// The colors a multi-pick has collected, oldest first.
    pub fn picks(&self) -> &[Color] {
        &self.picks
    }

    /// Swaps in a new screenshot and keeps the picks (`pick.loupe.open` while open).
    pub(crate) fn refreeze(&mut self, shot: Screenshot, monitors: MonitorLayout) {
        self.image = shot.image;
        self.scale = shot.scale;
        self.monitors = monitors;
    }

    /// The frozen pixel at `(x, y)`, or `bad_params` when it lies outside the screen.
    pub fn sample(&self, x: u32, y: u32) -> Result<Color, Error> {
        self.image.pixel(x, y).ok_or_else(|| {
            Error::bad_params(format!(
                "({x}, {y}) is outside the {}x{} screen",
                self.image.width(),
                self.image.height()
            ))
        })
    }

    /// Adds a multi-pick color, or `bad_params` once [`MAX_PICKS`] are held.
    pub(crate) fn push(&mut self, color: Color) -> Result<(), Error> {
        if self.picks.len() >= MAX_PICKS {
            return Err(Error::bad_params(format!(
                "a multi-pick holds at most {MAX_PICKS} colors; finish it first"
            )));
        }
        self.picks.push(color);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loupe() -> Loupe {
        let image = RgbaImage::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        Loupe::new(
            Screenshot {
                image,
                scale: ScaleFactor::new(2.0).unwrap(),
            },
            MonitorLayout::default(),
        )
    }

    #[test]
    fn samples_inside_and_rejects_outside() {
        let l = loupe();
        assert_eq!(l.sample(1, 0).unwrap().to_rgba8(), [0, 0, 255, 255]);
        assert_eq!(
            l.sample(2, 0).unwrap_err().code,
            anchan_core::ErrorCode::BadParams
        );
        assert_eq!(l.scale().get(), 2.0);
    }

    #[test]
    fn picks_are_capped_and_survive_a_refreeze() {
        let mut l = loupe();
        for _ in 0..MAX_PICKS {
            l.push(Color::BLACK).unwrap();
        }
        assert!(l.push(Color::BLACK).is_err());
        let image = RgbaImage::new(1, 1, vec![0; 4]).unwrap();
        l.refreeze(
            Screenshot {
                image: image.clone(),
                scale: ScaleFactor::default(),
            },
            MonitorLayout::default(),
        );
        assert_eq!(l.image(), &image);
        assert_eq!(l.picks().len(), MAX_PICKS);
    }
}
