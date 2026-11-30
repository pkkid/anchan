//! [`RgbaImage`], the pixel buffer shared by capture, the Snap document and the renderer, with
//! PNG decode and encode.

use std::io::Cursor;

use crate::geometry::PixelRect;
use crate::{Color, Error, ErrorCode};

/// The most pixels one image may hold: 2^28, a 16384 x 16384 screen. Larger headers are
/// rejected before anything is allocated.
pub const MAX_PIXELS: u64 = 1 << 28;

/// An 8-bit RGBA image with straight alpha, rows top to bottom, no padding.
///
/// The fields are private, so `pixels.len() == width * height * 4` always holds and the size
/// never exceeds [`MAX_PIXELS`].
#[derive(Clone, PartialEq, Eq)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl std::fmt::Debug for RgbaImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RgbaImage({}x{})", self.width, self.height)
    }
}

impl RgbaImage {
    /// An image from raw RGBA bytes. Fails with `bad_params` when the buffer length does not
    /// match the size, or the size is over [`MAX_PIXELS`].
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, Error> {
        let expected = byte_len(width, height)?;
        if pixels.len() != expected {
            return Err(Error::bad_params(format!(
                "a {width}x{height} RGBA image needs {expected} bytes, got {}",
                pixels.len()
            )));
        }
        Ok(RgbaImage {
            width,
            height,
            pixels,
        })
    }

    /// An image filled with one color.
    pub fn filled(width: u32, height: u32, color: Color) -> Result<Self, Error> {
        let len = byte_len(width, height)?;
        let px = color.to_rgba8();
        let pixels = px.iter().copied().cycle().take(len).collect();
        Ok(RgbaImage {
            width,
            height,
            pixels,
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The raw RGBA bytes.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The color at `(x, y)`, or `None` outside the image.
    pub fn pixel(&self, x: u32, y: u32) -> Option<Color> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = (usize::try_from(y).ok()? * usize::try_from(self.width).ok()?
            + usize::try_from(x).ok()?)
            * 4;
        let p = self.pixels.get(i..i + 4)?;
        Some(Color::from_rgba8(p[0], p[1], p[2], p[3]))
    }

    /// The part of the image under `rect`, clipped to the image. `None` when nothing is left.
    pub fn crop(&self, rect: PixelRect) -> Option<RgbaImage> {
        let x0 = i64::from(rect.x).clamp(0, i64::from(self.width));
        let y0 = i64::from(rect.y).clamp(0, i64::from(self.height));
        let x1 = (i64::from(rect.x) + i64::from(rect.width)).clamp(0, i64::from(self.width));
        let y1 = (i64::from(rect.y) + i64::from(rect.height)).clamp(0, i64::from(self.height));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let stride = usize::try_from(self.width).ok()? * 4;
        let (x0, x1) = (usize::try_from(x0).ok()?, usize::try_from(x1).ok()?);
        let (y0, y1) = (usize::try_from(y0).ok()?, usize::try_from(y1).ok()?);
        let mut pixels = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
        for y in y0..y1 {
            pixels.extend_from_slice(self.pixels.get(y * stride + x0 * 4..y * stride + x1 * 4)?);
        }
        Some(RgbaImage {
            width: u32::try_from(x1 - x0).ok()?,
            height: u32::try_from(y1 - y0).ok()?,
            pixels,
        })
    }

    /// Decodes a PNG of any color type and bit depth into 8-bit RGBA. A broken or oversized
    /// file fails with `bad_params`; nothing panics on hostile input.
    pub fn from_png(bytes: &[u8]) -> Result<Self, Error> {
        let limits = png::Limits {
            bytes: usize::try_from(MAX_PIXELS * 8).unwrap_or(usize::MAX),
        };
        let mut decoder = png::Decoder::new_with_limits(Cursor::new(bytes), limits);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(bad_png)?;
        let (w, h) = reader.info().size();
        byte_len(w, h)?;
        let size = reader
            .output_buffer_size()
            .ok_or_else(|| Error::bad_params("PNG is too large"))?;
        let mut buf = vec![0; size];
        let info = reader.next_frame(&mut buf).map_err(bad_png)?;
        let data = buf.get(..info.buffer_size()).unwrap_or(&buf);
        let pixels: Vec<u8> = match info.color_type {
            png::ColorType::Rgba => data.to_vec(),
            png::ColorType::Rgb => data
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[r, g, b]| [r, g, b, 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => data
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|&[g, a]| [g, g, g, a])
                .collect(),
            png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => {
                return Err(Error::bad_params("PNG palette was not expanded"));
            }
        };
        RgbaImage::new(info.width, info.height, pixels)
    }

    /// Encodes the image as an 8-bit RGBA PNG.
    pub fn to_png(&self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(encode_err)?;
        writer.write_image_data(&self.pixels).map_err(encode_err)?;
        writer.finish().map_err(encode_err)?;
        Ok(out)
    }
}

fn byte_len(width: u32, height: u32) -> Result<usize, Error> {
    let px = u64::from(width) * u64::from(height);
    if px > MAX_PIXELS {
        return Err(Error::bad_params(format!(
            "a {width}x{height} image is over the {MAX_PIXELS} pixel limit"
        )));
    }
    usize::try_from(px * 4).map_err(|_| Error::bad_params("image is too large"))
}

fn bad_png(e: png::DecodingError) -> Error {
    Error::bad_params(format!("not a readable PNG: {e}"))
}

fn encode_err(e: png::EncodingError) -> Error {
    Error::new(ErrorCode::Internal, format!("PNG encoding failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(color: png::ColorType, depth: png::BitDepth, w: u32, h: u32, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(color);
        e.set_depth(depth);
        let mut wr = e.write_header().unwrap();
        wr.write_image_data(data).unwrap();
        wr.finish().unwrap();
        out
    }

    #[test]
    fn new_checks_the_buffer_length_and_the_pixel_cap() {
        assert!(RgbaImage::new(2, 2, vec![0; 16]).is_ok());
        assert_eq!(
            RgbaImage::new(2, 2, vec![0; 15]).unwrap_err().code,
            ErrorCode::BadParams
        );
        assert!(RgbaImage::new(u32::MAX, u32::MAX, Vec::new()).is_err());
        assert!(RgbaImage::filled(1 << 15, 1 << 15, Color::from_rgba8(0, 0, 0, 0)).is_err());
    }

    #[test]
    fn pixel_and_crop_stay_in_bounds() {
        let mut px = Vec::new();
        for i in 0..6u8 {
            px.extend([i, 0, 0, 255]);
        }
        let img = RgbaImage::new(3, 2, px).unwrap();
        assert_eq!(img.pixel(2, 1).unwrap().to_rgba8(), [5, 0, 0, 255]);
        assert_eq!(img.pixel(3, 0), None);
        let c = img
            .crop(PixelRect {
                x: 1,
                y: -5,
                width: 10,
                height: 6,
            })
            .unwrap();
        assert_eq!((c.width(), c.height()), (2, 1));
        assert_eq!(c.pixels(), &[1, 0, 0, 255, 2, 0, 0, 255]);
        let off = PixelRect {
            x: 9,
            y: 0,
            width: 1,
            height: 1,
        };
        assert_eq!(img.crop(off), None);
        let huge = PixelRect {
            x: i32::MIN,
            y: i32::MIN,
            width: u32::MAX,
            height: u32::MAX,
        };
        assert_eq!(img.crop(huge).unwrap(), img);
    }

    #[test]
    fn png_round_trips() {
        let img = RgbaImage::new(2, 1, vec![1, 2, 3, 4, 250, 251, 252, 253]).unwrap();
        assert_eq!(RgbaImage::from_png(&img.to_png().unwrap()).unwrap(), img);
    }

    #[test]
    fn png_color_types_expand_to_rgba() {
        use png::{BitDepth::*, ColorType::*};
        let rgb = png_of(Rgb, Eight, 1, 1, &[10, 20, 30]);
        let gray = png_of(Grayscale, Eight, 1, 1, &[7]);
        let gray_a = png_of(GrayscaleAlpha, Eight, 1, 1, &[7, 9]);
        let rgba16 = png_of(Rgba, Sixteen, 1, 1, &[1, 0, 2, 0, 3, 0, 255, 255]);
        let cases = [
            (rgb, [10, 20, 30, 255]),
            (gray, [7, 7, 7, 255]),
            (gray_a, [7, 7, 7, 9]),
            (rgba16, [1, 2, 3, 255]),
        ];
        for (bytes, want) in cases {
            let img = RgbaImage::from_png(&bytes).unwrap();
            assert_eq!(img.pixel(0, 0).unwrap().to_rgba8(), want);
        }
    }

    #[test]
    fn broken_png_is_bad_params() {
        let good = png_of(png::ColorType::Rgb, png::BitDepth::Eight, 1, 1, &[1, 2, 3]);
        for bad in [&b""[..], b"not a png", &good[..good.len() / 2]] {
            assert_eq!(
                RgbaImage::from_png(bad).unwrap_err().code,
                ErrorCode::BadParams
            );
        }
    }
}
