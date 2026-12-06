//! Image encoders for Snap output: PNG, JPEG and WebP (docs/product.md §2, Output).
//!
//! [`encode`] turns a rendered [`RgbaImage`] into file bytes. Every encoder is pure Rust:
//!
//! - **PNG** is 8-bit RGBA, lossless, through `anchan-core`'s encoder, so a PNG export decodes
//!   to exactly the rendered pixels.
//! - **JPEG** has no alpha, so the image is laid over white first. `quality` is 1 to 100.
//! - **WebP** is lossless (VP8L), the only kind a pure Rust encoder writes today; it keeps
//!   alpha and ignores `quality`. WebP is at most [`MAX_WEBP_SIDE`] px a side.
//!
//! Scale is the renderer's job: render at 0.5x, 1x or 2x, then encode the result.

use std::fmt;
use std::str::FromStr;

use anchan_core::{Error, RgbaImage};

/// The JPEG quality used when none is given.
pub const DEFAULT_JPEG_QUALITY: u8 = 90;

/// The widest or tallest WebP image.
pub const MAX_WEBP_SIDE: u32 = 16_384;

/// The widest or tallest JPEG image.
pub const MAX_JPEG_SIDE: u32 = u16::MAX as u32;

/// An output file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    /// Lossless PNG with alpha.
    Png,
    /// Lossy JPEG, flattened onto white.
    Jpeg,
    /// Lossless WebP with alpha.
    Webp,
}

impl Format {
    /// Every format, in menu order.
    pub const ALL: [Format; 3] = [Format::Png, Format::Jpeg, Format::Webp];

    /// The id commands use: `png`, `jpeg` or `webp`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpeg",
            Format::Webp => "webp",
        }
    }

    /// The usual file extension, without the dot.
    pub const fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Webp => "webp",
        }
    }

    /// The format a file extension names (`png`, `jpg`, `jpeg`, `webp`, any case).
    pub fn from_extension(ext: &str) -> Option<Format> {
        match ext.to_ascii_lowercase().as_str() {
            "png" => Some(Format::Png),
            "jpg" | "jpeg" => Some(Format::Jpeg),
            "webp" => Some(Format::Webp),
            _ => None,
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Format {
    type Err = Error;
    fn from_str(s: &str) -> Result<Format, Error> {
        Format::ALL
            .into_iter()
            .find(|f| f.as_str() == s)
            .ok_or_else(|| Error::bad_params(format!("unknown image format `{s}`")))
    }
}

/// Encodes `image` as `format`. `quality` (1 to 100) is for JPEG only; `None` means
/// [`DEFAULT_JPEG_QUALITY`]. An image over the format's size limit is `bad_params`.
pub fn encode(image: &RgbaImage, format: Format, quality: Option<u8>) -> Result<Vec<u8>, Error> {
    if let Some(q) = quality
        && !(1..=100).contains(&q)
    {
        return Err(Error::bad_params("quality must be 1 to 100"));
    }
    match format {
        Format::Png => image.to_png(),
        Format::Jpeg => encode_jpeg(image, quality.unwrap_or(DEFAULT_JPEG_QUALITY)),
        Format::Webp => encode_webp(image),
    }
}

fn too_large(format: Format, max: u32) -> Error {
    Error::bad_params(format!(
        "a {format} image is at most {max} px a side; export a smaller scale or as PNG"
    ))
}

fn encode_jpeg(image: &RgbaImage, quality: u8) -> Result<Vec<u8>, Error> {
    let (w, h) = (image.width(), image.height());
    let (Ok(w16), Ok(h16)) = (u16::try_from(w), u16::try_from(h)) else {
        return Err(too_large(Format::Jpeg, MAX_JPEG_SIDE));
    };
    let rgb = over_white(image);
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality)
        .encode(&rgb, w16, h16, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| Error::internal(format!("JPEG encode failed: {e}")))?;
    Ok(out)
}

/// The image's RGB bytes laid over opaque white.
fn over_white(image: &RgbaImage) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(image.pixels().len() / 4 * 3);
    for &[r, g, b, a] in image.pixels().as_chunks::<4>().0 {
        let a = u16::from(a);
        // c*a + 255*(255-a), divided by 255 with rounding; fits u16 and the result fits u8.
        let blend = |c: u8| ((u16::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
        rgb.extend_from_slice(&[blend(r), blend(g), blend(b)]);
    }
    rgb
}

fn encode_webp(image: &RgbaImage) -> Result<Vec<u8>, Error> {
    let (w, h) = (image.width(), image.height());
    if w > MAX_WEBP_SIDE || h > MAX_WEBP_SIDE {
        return Err(too_large(Format::Webp, MAX_WEBP_SIDE));
    }
    let mut out = Vec::new();
    image_webp::WebPEncoder::new(&mut out)
        .encode(image.pixels(), w, h, image_webp::ColorType::Rgba8)
        .map_err(|e| Error::internal(format!("WebP encode failed: {e}")))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_round_trip_their_ids_and_extensions() {
        for f in Format::ALL {
            assert_eq!(f.as_str().parse::<Format>().unwrap(), f);
            assert_eq!(Format::from_extension(f.extension()), Some(f));
        }
        assert_eq!(Format::from_extension("JPEG"), Some(Format::Jpeg));
        assert_eq!(Format::from_extension("gif"), None);
        assert!("gif".parse::<Format>().is_err());
    }

    #[test]
    fn over_white_flattens_alpha() {
        let img = RgbaImage::new(2, 1, vec![0, 0, 0, 0, 10, 20, 30, 255]).unwrap();
        assert_eq!(over_white(&img), vec![255, 255, 255, 10, 20, 30]);
    }
}
