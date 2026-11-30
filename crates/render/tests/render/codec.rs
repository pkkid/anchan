//! Codecs: PNG, JPEG and WebP encode at 0.5x, 1x and 2x and decode back to the render.

use std::io::Cursor;

use shade_core::{Color, ErrorCode, RgbaImage};
use shade_render::codec::{self, Format, MAX_WEBP_SIDE};
use shade_render::frame::{Background, Frame};
use shade_render::{Renderer, Scene};

/// 40 x 24 with a translucent strip, so alpha handling shows.
fn shot() -> RgbaImage {
    let (w, h) = (40u32, 24u32);
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let a = if y < 4 { 128 } else { 255 };
            px.extend_from_slice(&[(x * 6) as u8, (y * 10) as u8, 120, a]);
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

fn render(scale: f64) -> RgbaImage {
    let source = shot();
    let frame = Frame {
        background: Background::Solid(Color::from_rgba8(20, 40, 60, 255)),
        padding: 10.0,
        ..Frame::default()
    };
    let scene = Scene {
        source: &source,
        crop: None,
        rotation: 0,
        frame: &frame,
        export_crop: None,
        items: &[],
    };
    Renderer::new().render(&scene, scale).unwrap()
}

fn decode_jpeg(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let px = d.decode().unwrap();
    let (w, h) = d.dimensions().unwrap();
    (w as u32, h as u32, px)
}

fn decode_webp(bytes: &[u8]) -> RgbaImage {
    let mut d = image_webp::WebPDecoder::new(Cursor::new(bytes)).unwrap();
    let (w, h) = d.dimensions();
    let mut buf = vec![0; d.output_buffer_size().unwrap()];
    d.read_image(&mut buf).unwrap();
    assert!(d.has_alpha());
    RgbaImage::new(w, h, buf).unwrap()
}

#[test]
fn every_format_encodes_at_every_scale() {
    let base = render(1.0);
    for scale in [0.5, 1.0, 2.0] {
        let image = render(scale);
        let (w, h) = (image.width(), image.height());
        let want = |v: u32| (f64::from(v) * scale).round() as u32;
        assert_eq!((w, h), (want(base.width()), want(base.height())), "{scale}");

        let png = codec::encode(&image, Format::Png, None).unwrap();
        assert_eq!(RgbaImage::from_png(&png).unwrap(), image, "png {scale}");

        let webp = codec::encode(&image, Format::Webp, Some(10)).unwrap();
        assert_eq!(decode_webp(&webp), image, "webp is lossless at {scale}");

        let jpeg = codec::encode(&image, Format::Jpeg, Some(95)).unwrap();
        let (jw, jh, rgb) = decode_jpeg(&jpeg);
        assert_eq!((jw, jh), (w, h), "jpeg {scale}");
        // Lossy, but close on average; the frame background is opaque.
        let total: u64 = image
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(rgb.as_chunks::<3>().0)
            .map(|(a, b)| (0..3).map(|i| u64::from(a[i].abs_diff(b[i]))).sum::<u64>())
            .sum();
        let mean = total as f64 / (f64::from(w * h) * 3.0);
        assert!(mean < 6.0, "jpeg mean error {mean} at {scale}");
    }
}

#[test]
fn jpeg_lays_transparency_over_white() {
    let clear = RgbaImage::filled(8, 8, Color::from_rgba8(0, 0, 0, 0)).unwrap();
    let jpeg = codec::encode(&clear, Format::Jpeg, None).unwrap();
    let (_, _, rgb) = decode_jpeg(&jpeg);
    assert!(rgb.iter().all(|&c| c >= 250), "{rgb:?}");
}

#[test]
fn quality_and_size_limits_are_bad_params() {
    let image = RgbaImage::filled(4, 4, Color::WHITE).unwrap();
    for q in [0, 101] {
        let err = codec::encode(&image, Format::Jpeg, Some(q)).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams);
    }
    let wide = RgbaImage::filled(MAX_WEBP_SIDE + 1, 1, Color::WHITE).unwrap();
    let err = codec::encode(&wide, Format::Webp, None).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadParams);
    assert!(codec::encode(&wide, Format::Png, None).is_ok());
}
