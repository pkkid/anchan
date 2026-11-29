//! [`RgbaImage`], the pixel buffer every platform call trades in.
//!
//! The type lives in `shade-core` (`shade_core::image`) so the Snap document and the renderer
//! share it; this module re-exports it so platform callers keep their paths.

pub use shade_core::image::{MAX_PIXELS, RgbaImage};

#[cfg(test)]
mod tests {
    #[test]
    fn the_re_export_is_the_core_type() {
        let img: shade_core::RgbaImage = super::RgbaImage::new(1, 1, vec![0; 4]).unwrap();
        assert_eq!(super::MAX_PIXELS, shade_core::image::MAX_PIXELS);
        assert_eq!(img.width(), 1);
    }
}
