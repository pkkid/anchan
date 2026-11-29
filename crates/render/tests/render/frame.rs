//! The pipeline and the frame: exact 1x copies, crop and rotation, scales, limits, and
//! fingerprints for each background kind, radius, balance, shadow, border and aspect ratio.

use shade_core::geometry::PixelRect;
use shade_core::{Color, ErrorCode, RgbaImage};
use shade_render::frame::{Background, Border, Frame, Gradient, GradientKind, Shadow, Stop};
use shade_render::{Renderer, Scene};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

use crate::support::assert_fingerprint;

fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgba8(r, g, b, 255)
}

/// 48 x 32: four colored quadrants, a dark diagonal and a white pixel at the top-left, so crop,
/// rotation and resampling all show.
fn shot() -> RgbaImage {
    let (w, h) = (48u32, 32u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let c = if x == 0 && y == 0 {
                [255, 255, 255, 255]
            } else if x * h / w == y {
                [30, 30, 40, 255]
            } else {
                match (x < w / 2, y < h / 2) {
                    (true, true) => [230, 80, 70, 255],
                    (false, true) => [70, 170, 90, 255],
                    (true, false) => [60, 110, 220, 255],
                    (false, false) => [240, 200, 60, 255],
                }
            };
            px.extend_from_slice(&c);
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

/// 48 x 32 light grey with a dark block close to the top-left: margins of 2, 4, 26 and 18.
fn uneven() -> RgbaImage {
    let (w, h) = (48u32, 32u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let inside = (2..22).contains(&x) && (4..14).contains(&y);
            px.extend_from_slice(if inside {
                &[40, 60, 90, 255]
            } else {
                &[235, 235, 235, 255]
            });
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

/// An 8 x 8 checker for image backgrounds.
fn checker() -> RgbaImage {
    let mut px = Vec::new();
    for y in 0..8u32 {
        for x in 0..8u32 {
            px.extend_from_slice(if (x / 2 + y / 2) % 2 == 0 {
                &[120, 70, 160, 255]
            } else {
                &[250, 220, 120, 255]
            });
        }
    }
    RgbaImage::new(8, 8, px).unwrap()
}

fn scene<'a>(source: &'a RgbaImage, frame: &'a Frame<'a>) -> Scene<'a> {
    Scene {
        source,
        crop: None,
        rotation: 0,
        frame,
        export_crop: None,
        items: &[],
    }
}

fn render(s: &Scene<'_>, scale: f64) -> Pixmap {
    Renderer::new().render_pixmap(s, scale).unwrap()
}

/// Lays `cells` out left to right with a gap, on transparency.
fn sheet(cells: &[Pixmap]) -> Pixmap {
    let gap = 4;
    let w = cells.iter().map(|c| c.width() + gap).sum::<u32>() + gap;
    let h = cells.iter().map(Pixmap::height).max().unwrap() + 2 * gap;
    let mut out = Pixmap::new(w, h).unwrap();
    let mut x = gap;
    for c in cells {
        out.draw_pixmap(
            x as i32,
            gap as i32,
            c.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        x += c.width() + gap;
    }
    out
}

fn solid(c: Color) -> Frame<'static> {
    Frame {
        background: Background::Solid(c),
        padding: 25.0,
        ..Frame::default()
    }
}

fn stops(colors: &[(f64, Color)]) -> Vec<Stop> {
    colors
        .iter()
        .map(|&(offset, color)| Stop { offset, color })
        .collect()
}

fn gradient(kind: GradientKind, angle: f64, s: Vec<Stop>) -> Frame<'static> {
    Frame {
        background: Background::Gradient(Gradient {
            kind,
            angle,
            stops: s,
        }),
        padding: 25.0,
        ..Frame::default()
    }
}

fn pixel(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let c = p.pixel(x, y).unwrap().demultiply();
    [c.red(), c.green(), c.blue(), c.alpha()]
}

#[test]
fn no_frame_at_1x_copies_the_source_exactly() {
    let src = shot();
    let frame = Frame::default();
    let out = Renderer::new().render(&scene(&src, &frame), 1.0).unwrap();
    assert_eq!(out, src);
}

#[test]
fn translucent_pixels_keep_their_exact_bytes_at_1x() {
    // Every alpha with odd color values, transparent included: a premultiplied round trip
    // would change most of these.
    let mut px = Vec::new();
    for a in 0..=255u8 {
        px.extend_from_slice(&[1, a.wrapping_mul(7), 255 - a, a]);
    }
    let src = RgbaImage::new(16, 16, px).unwrap();
    let frame = Frame::default();
    let mut r = Renderer::new();
    assert_eq!(r.render(&scene(&src, &frame), 1.0).unwrap(), src);
    let crop = PixelRect {
        x: 2,
        y: 3,
        width: 9,
        height: 5,
    };
    let cropped = src.crop(crop).unwrap();
    let s = Scene {
        crop: Some(crop),
        rotation: 2,
        ..scene(&src, &frame)
    };
    let out = r.render(&s, 1.0).unwrap();
    for y in 0..5 {
        for x in 0..9 {
            assert_eq!(out.pixel(8 - x, 4 - y), cropped.pixel(x, y), "{x},{y}");
        }
    }
}

#[test]
fn crop_and_rotation_map_every_pixel() {
    let src = shot();
    let frame = Frame::default();
    let crop = PixelRect {
        x: 3,
        y: 5,
        width: 20,
        height: 11,
    };
    let cropped = src.crop(crop).unwrap();
    for turns in 0..4u8 {
        let s = Scene {
            crop: Some(crop),
            rotation: turns,
            ..scene(&src, &frame)
        };
        let out = render(&s, 1.0);
        let (w, h) = if turns % 2 == 1 { (11, 20) } else { (20, 11) };
        assert_eq!((out.width(), out.height()), (w, h), "turns {turns}");
        for y in 0..11u32 {
            for x in 0..20u32 {
                let (ox, oy) = match turns {
                    1 => (10 - y, x),
                    2 => (19 - x, 10 - y),
                    3 => (y, 19 - x),
                    _ => (x, y),
                };
                let want = cropped.pixel(x, y).unwrap().to_rgba8();
                assert_eq!(pixel(&out, ox, oy), want, "turns {turns} at {x},{y}");
            }
        }
    }
}

#[test]
fn preview_and_export_share_one_layout() {
    let src = shot();
    let frame = Frame {
        radius: 6.0,
        shadow: Shadow {
            size: 6.0,
            offset: 3.0,
            opacity: 0.5,
        },
        ..solid(rgb(200, 210, 230))
    };
    let s = scene(&src, &frame);
    let full = render(&s, 1.0);
    // Padding is 25% of 32 = 8 on each side.
    assert_eq!((full.width(), full.height()), (64, 48));
    let double = render(&s, 2.0);
    assert_eq!((double.width(), double.height()), (128, 96));
    let half = render(&s, 0.5);
    assert_eq!((half.width(), half.height()), (32, 24));
    // A spot away from edges and the diagonal is the same color at every scale.
    let mid = pixel(&full, 40, 12);
    for at in [pixel(&double, 81, 25), pixel(&half, 20, 6)] {
        assert!(
            at.iter().zip(mid).all(|(a, b)| a.abs_diff(b) <= 2),
            "{at:?} vs {mid:?}"
        );
    }
}

#[test]
fn export_crop_cuts_the_framed_image() {
    let src = shot();
    let frame = solid(rgb(20, 20, 20));
    let full = render(&scene(&src, &frame), 1.0);
    let rect = PixelRect {
        x: 5,
        y: 6,
        width: 30,
        height: 20,
    };
    let s = Scene {
        export_crop: Some(rect),
        ..scene(&src, &frame)
    };
    let part = render(&s, 1.0);
    assert_eq!((part.width(), part.height()), (30, 20));
    for y in 0..20 {
        for x in 0..30 {
            assert_eq!(pixel(&part, x, y), pixel(&full, x + 5, y + 6));
        }
    }
    let outside = Scene {
        export_crop: Some(PixelRect {
            x: 500,
            y: 0,
            width: 10,
            height: 10,
        }),
        ..scene(&src, &frame)
    };
    let err = Renderer::new().render(&outside, 1.0).unwrap_err();
    assert_eq!(err.code, ErrorCode::BadParams);
}

#[test]
fn export_crop_keeps_shadow_from_outside_it() {
    let src = shot();
    let frame = Frame {
        shadow: Shadow {
            size: 12.0,
            offset: 4.0,
            opacity: 0.8,
        },
        ..solid(rgb(240, 240, 244))
    };
    let full = render(&scene(&src, &frame), 1.0);
    // A strip of the bottom margin, wholly in the shadow, cut off from the shot above it.
    let rect = PixelRect {
        x: 10,
        y: 42,
        width: 40,
        height: 5,
    };
    let s = Scene {
        export_crop: Some(rect),
        ..scene(&src, &frame)
    };
    let part = render(&s, 1.0);
    for y in 0..5 {
        for x in 0..40 {
            assert_eq!(pixel(&part, x, y), pixel(&full, x + 10, y + 42), "{x},{y}");
        }
    }
    assert_ne!(pixel(&part, 20, 0), [240, 240, 244, 255]);
}

#[test]
fn huge_sizes_are_refused_before_allocating() {
    let src = shot();
    let wide = RgbaImage::filled(2048, 2048, Color::WHITE).unwrap();
    let cases: Vec<(&RgbaImage, Frame<'static>, f64)> = vec![
        // Padding far past the canvas limit, finite and not.
        (
            &src,
            Frame {
                padding: 1e7,
                ..Frame::default()
            },
            1.0,
        ),
        (
            &src,
            Frame {
                padding: 1e308,
                ..Frame::default()
            },
            1.0,
        ),
        (
            &src,
            Frame {
                padding: f64::INFINITY,
                ..Frame::default()
            },
            1.0,
        ),
        // The widest aspect ratio on a canvas that is already wide.
        (
            &wide,
            Frame {
                aspect: Some((1000, 1)),
                ..Frame::default()
            },
            1.0,
        ),
        // Within the side limit but over the pixel limit once scaled.
        (&wide, Frame::default(), 16.0),
        // A shadow far past the canvas limit.
        (
            &src,
            Frame {
                shadow: Shadow {
                    size: f64::MAX,
                    ..Shadow::default()
                },
                ..Frame::default()
            },
            1.0,
        ),
        (
            &src,
            Frame {
                shadow: Shadow {
                    size: 4.0,
                    offset: -1e300,
                    opacity: 0.5,
                },
                ..Frame::default()
            },
            1.0,
        ),
        // A valid shadow whose blur buffer at this scale would be over the limit.
        (
            &src,
            Frame {
                shadow: Shadow {
                    size: 65536.0,
                    offset: 0.0,
                    opacity: 0.5,
                },
                ..Frame::default()
            },
            16.0,
        ),
        // Scales out of range.
        (&src, Frame::default(), 1e9),
        (&src, Frame::default(), 0.0),
        (&src, Frame::default(), f64::NAN),
        (&src, Frame::default(), -1.0),
    ];
    let mut r = Renderer::new();
    for (img, frame, scale) in &cases {
        let err = r.render(&scene(img, frame), *scale).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams, "{frame:?} at {scale}");
    }
    // The largest padding doc allows (100%) still renders.
    let max_pad = Frame {
        padding: 100.0,
        ..Frame::default()
    };
    let out = render(&scene(&src, &max_pad), 1.0);
    assert_eq!((out.width(), out.height()), (48 + 64, 32 + 64));
    // Layout alone never allocates the canvas, so a too-big frame fails there too.
    let huge = Frame {
        padding: 1e7,
        ..Frame::default()
    };
    assert!(Renderer::layout(&scene(&src, &huge)).is_err());
}

#[test]
fn bad_crops_are_refused() {
    let src = shot();
    let frame = Frame::default();
    for crop in [
        PixelRect {
            x: 40,
            y: 0,
            width: 9,
            height: 1,
        },
        PixelRect {
            x: -1,
            y: 0,
            width: 1,
            height: 1,
        },
        PixelRect {
            x: 0,
            y: 0,
            width: 0,
            height: 1,
        },
    ] {
        let s = Scene {
            crop: Some(crop),
            ..scene(&src, &frame)
        };
        let err = Renderer::new().render(&s, 1.0).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams, "{crop:?}");
    }
}

#[test]
fn balance_evens_the_margins() {
    let src = uneven();
    let frame = Frame {
        balance: true,
        ..Frame::default()
    };
    let l = Renderer::layout(&scene(&src, &frame)).unwrap();
    // Margins 2 / 4 / 26 / 18 all grow to 26.
    assert_eq!(
        (
            l.balance.left,
            l.balance.top,
            l.balance.right,
            l.balance.bottom
        ),
        (24, 22, 0, 8)
    );
    assert_eq!(l.canvas, (48 + 24, 32 + 30));
    let out = render(&scene(&src, &frame), 1.0);
    // The block now sits 26 px from every edge.
    let dark = |x, y| pixel(&out, x, y) == [40, 60, 90, 255];
    let w = out.width();
    let h = out.height();
    assert!(dark(26, 26) && dark(w - 27, h - 27));
    assert!(!dark(25, 26) && !dark(26, 25) && !dark(w - 26, h - 27) && !dark(w - 27, h - 26));
    // A flat image has nothing to balance.
    let flat = RgbaImage::filled(10, 10, Color::WHITE).unwrap();
    assert_eq!(
        Renderer::layout(&scene(&flat, &frame)).unwrap().canvas,
        (10, 10)
    );
}

#[test]
fn solid_none_and_image_backgrounds_match_their_fingerprint() {
    let src = shot();
    let bg = checker();
    let sky = rgb(53, 132, 228);
    let none = Frame {
        padding: 25.0,
        radius: 8.0,
        ..Frame::default()
    };
    let image = Frame {
        background: Background::Image(&bg),
        padding: 25.0,
        radius: 4.0,
        ..Frame::default()
    };
    let rounded = Frame {
        radius: 10.0,
        ..solid(sky)
    };
    let translucent = solid(Color::new(0.9, 0.3, 0.3, 0.5).unwrap());
    let uneven_src = uneven();
    let balanced = Frame {
        balance: true,
        radius: 6.0,
        ..solid(sky)
    };
    let rotated = Scene {
        rotation: 1,
        ..scene(&src, &rounded)
    };
    let cells = vec![
        render(&scene(&src, &none), 1.0),
        render(&scene(&src, &solid(sky)), 1.0),
        render(&scene(&src, &rounded), 1.0),
        render(&rotated, 1.0),
        render(&scene(&src, &translucent), 1.0),
        render(&scene(&src, &image), 1.0),
        render(&scene(&uneven_src, &balanced), 1.0),
    ];
    assert_fingerprint("frame-solid", &sheet(&cells));
}

#[test]
fn gradient_backgrounds_match_their_fingerprint() {
    let src = shot();
    let (a, b, c) = (rgb(87, 227, 137), rgb(53, 132, 228), rgb(192, 97, 203));
    let five = stops(&[
        (0.0, rgb(246, 97, 81)),
        (0.25, rgb(246, 211, 45)),
        (0.5, rgb(51, 209, 122)),
        (0.75, rgb(53, 132, 228)),
        (1.0, rgb(192, 97, 203)),
    ]);
    let frames = [
        gradient(GradientKind::Linear, 90.0, stops(&[(0.0, a), (1.0, b)])),
        gradient(
            GradientKind::Linear,
            135.0,
            stops(&[(0.0, a), (0.5, b), (1.0, c)]),
        ),
        gradient(GradientKind::Linear, 0.0, five.clone()),
        gradient(
            GradientKind::Radial,
            0.0,
            stops(&[(0.0, c), (1.0, rgb(20, 20, 40))]),
        ),
        gradient(GradientKind::Conic, 0.0, five.clone()),
        gradient(GradientKind::Conic, 45.0, stops(&[(0.0, a), (1.0, b)])),
        gradient(
            GradientKind::Linear,
            90.0,
            stops(&[(0.0, Color::TRANSPARENT), (1.0, b)]),
        ),
    ];
    let cells: Vec<Pixmap> = frames
        .iter()
        .map(|f| render(&scene(&src, f), 1.0))
        .collect();
    assert_fingerprint("frame-gradient", &sheet(&cells));
}

#[test]
fn shadow_and_border_match_their_fingerprint() {
    let src = shot();
    let paper = rgb(240, 240, 244);
    let shadow = Shadow {
        size: 8.0,
        offset: 3.0,
        opacity: 0.5,
    };
    let border = Border {
        width: 3.0,
        color: rgb(255, 255, 255),
    };
    let frames = [
        Frame {
            shadow,
            ..solid(paper)
        },
        Frame {
            shadow: Shadow {
                offset: -4.0,
                ..shadow
            },
            radius: 8.0,
            ..solid(paper)
        },
        Frame {
            border,
            ..solid(rgb(40, 44, 52))
        },
        Frame {
            border: Border {
                width: 2.0,
                color: Color::new(0.0, 0.0, 0.0, 0.6).unwrap(),
            },
            radius: 10.0,
            shadow,
            ..solid(paper)
        },
        Frame {
            shadow,
            radius: 6.0,
            ..Frame {
                padding: 25.0,
                ..Frame::default()
            }
        },
    ];
    let mut cells: Vec<Pixmap> = frames
        .iter()
        .map(|f| render(&scene(&src, f), 1.0))
        .collect();
    // The same frame at 2x: shadow, radius and border scale with the image.
    cells.push(render(&scene(&src, &frames[3]), 2.0));
    assert_fingerprint("frame-shadow-border", &sheet(&cells));
}

#[test]
fn aspect_presets_match_their_fingerprint() {
    let src = shot();
    let uneven_src = uneven();
    let bg = rgb(53, 132, 228);
    let with = |aspect| Frame {
        aspect: Some(aspect),
        radius: 4.0,
        ..solid(bg)
    };
    let presets = [(1, 1), (16, 9), (9, 16), (4, 3), (3, 4)];
    let mut cells: Vec<Pixmap> = presets
        .iter()
        .map(|&a| {
            let f = with(a);
            let out = render(&scene(&src, &f), 1.0);
            let (w, h) = (f64::from(out.width()), f64::from(out.height()));
            let want = f64::from(a.0) / f64::from(a.1);
            // Within one pixel of the ratio, and never smaller than the padded shot.
            assert!((w - h * want).abs() <= want.max(1.0), "{a:?}: {w}x{h}");
            assert!(w >= 64.0 && h >= 48.0, "{a:?}: {w}x{h}");
            out
        })
        .collect();
    let balanced = Frame {
        balance: true,
        ..with((16, 9))
    };
    cells.push(render(&scene(&uneven_src, &balanced), 1.0));
    assert_fingerprint("frame-aspect", &sheet(&cells));
}
