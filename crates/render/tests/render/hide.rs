//! Hides: fingerprints for blur, pixelate and redact in each outline, the no-leak check for
//! redact at every export scale, the bounded-variance check for a full-strength blur, and that
//! moving a hide or changing the frame keeps it correct.

use shade_core::geometry::PixelRect;
use shade_core::{Color, ErrorCode, Rect, RgbaImage};
use shade_render::frame::{Background, Frame};
use shade_render::hide::{Hide, Mode, Outline};
use shade_render::{Item, Renderer, Scene};
use tiny_skia::Pixmap;

use crate::support::assert_fingerprint;

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h).unwrap()
}

fn hide(mode: Mode, r: Rect, outline: Outline, strength: f64) -> Item {
    Item::Hide(Hide {
        rect: r,
        mode,
        strength,
        outline,
        color: Color::from_rgba8(20, 22, 28, 255),
    })
}

/// A cheap deterministic hash, for test patterns.
fn hash(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

/// Dark "text" on white: rows of 7 by 11 px glyph cells, each a random set of 2 px strokes,
/// with a colored band below so blur and pixelate show color too.
fn text_shot(w: u32, h: u32) -> RgbaImage {
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (cx, cy) = (x / 8, y / 14);
            let (ix, iy) = (x % 8, y % 14);
            let bits = hash(cx, cy);
            let ink = iy < 11
                && ix < 7
                && ((ix < 2 && bits & 1 != 0)
                    || (ix >= 5 && bits & 2 != 0)
                    || (iy < 2 && bits & 4 != 0)
                    || ((5..7).contains(&iy) && bits & 8 != 0)
                    || (iy >= 9 && bits & 16 != 0)
                    || ((3..5).contains(&ix) && bits & 32 != 0));
            let c = if y >= h - 30 {
                [(x * 255 / w) as u8, 120, (255 - x * 255 / w) as u8, 255]
            } else if ink {
                [25, 25, 30, 255]
            } else {
                [250, 250, 250, 255]
            };
            px.extend_from_slice(&c);
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

fn plain() -> Frame<'static> {
    Frame {
        background: Background::None,
        ..Frame::default()
    }
}

struct Opts<'a> {
    frame: Frame<'a>,
    crop: Option<PixelRect>,
    rotation: u8,
    export_crop: Option<PixelRect>,
    scale: f64,
}

impl Default for Opts<'_> {
    fn default() -> Self {
        Opts {
            frame: plain(),
            crop: None,
            rotation: 0,
            export_crop: None,
            scale: 1.0,
        }
    }
}

fn scene<'a>(source: &'a RgbaImage, items: &'a [Item], o: &'a Opts<'a>) -> Scene<'a> {
    Scene {
        source,
        crop: o.crop,
        rotation: o.rotation,
        frame: &o.frame,
        export_crop: o.export_crop,
        items,
    }
}

fn render_pixmap(source: &RgbaImage, items: &[Item], o: &Opts<'_>) -> Pixmap {
    Renderer::new()
        .render_pixmap(&scene(source, items, o), o.scale)
        .unwrap()
}

fn render(source: &RgbaImage, items: &[Item], o: &Opts<'_>) -> RgbaImage {
    Renderer::new()
        .render(&scene(source, items, o), o.scale)
        .unwrap()
}

/// The three outlines side by side, each `mode` at `strength`.
fn outlines(mode: Mode, strength: f64) -> Vec<Item> {
    [Outline::Rect, Outline::Rounded, Outline::Ellipse]
        .into_iter()
        .enumerate()
        .map(|(i, o)| {
            hide(
                mode,
                rect(10.0 + 100.0 * i as f64, 12.0, 84.0, 96.0),
                o,
                strength,
            )
        })
        .collect()
}

#[test]
fn blur_matches_its_fingerprint() {
    let shot = text_shot(310, 130);
    let mut items = outlines(Mode::Blur, 50.0);
    // A light blur too, at the bottom right over the color band.
    items.push(hide(
        Mode::Blur,
        rect(230.0, 96.0, 70.0, 30.0),
        Outline::Rect,
        0.0,
    ));
    let p = render_pixmap(&shot, &items, &Opts::default());
    assert_fingerprint("hide-blur", &p);
}

#[test]
fn pixelate_matches_its_fingerprint() {
    let shot = text_shot(310, 130);
    let mut items = outlines(Mode::Pixelate, 25.0);
    items.push(hide(
        Mode::Pixelate,
        rect(230.0, 96.0, 70.0, 30.0),
        Outline::Rect,
        100.0,
    ));
    let p = render_pixmap(&shot, &items, &Opts::default());
    assert_fingerprint("hide-pixelate", &p);
}

#[test]
fn redact_matches_its_fingerprint() {
    let shot = text_shot(310, 130);
    let mut items = outlines(Mode::Redact, 50.0);
    // A translucent color still covers completely.
    items.push(Item::Hide(Hide {
        rect: rect(230.5, 96.4, 70.0, 30.0),
        mode: Mode::Redact,
        strength: 0.0,
        outline: Outline::Rect,
        color: Color::from_rgba8(200, 30, 40, 60),
    }));
    let p = render_pixmap(&shot, &items, &Opts::default());
    assert_fingerprint("hide-redact", &p);
}

/// A source whose pixels under `r` (centers inside, edges inclusive) all have blue 255 and
/// whose other pixels all have blue 0. Every color the renderer could make without reading a
/// pixel under the redact (the other pixels, the black redact, a clear background and blends
/// of them) has blue 0, so any blue in the output is a leak.
fn marked(w: u32, h: u32, r: Rect) -> RgbaImage {
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (cx, cy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let under = cx >= r.x() && cx <= r.right() && cy >= r.y() && cy <= r.bottom();
            let (a, b) = ((x * 37 % 256) as u8, (y * 53 % 256) as u8);
            px.extend_from_slice(&if under {
                [a, b, 255, 255]
            } else {
                [a, b, 0, 255]
            });
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

fn leaks(out: &RgbaImage) -> usize {
    out.pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[2] != 0)
        .count()
}

#[test]
fn no_pixel_under_a_redact_survives_at_any_scale() {
    let r = rect(17.3, 11.6, 41.2, 23.9);
    let shot = marked(80, 50, r);
    let black = Color::from_rgba8(0, 0, 0, 255);
    let redact = Item::Hide(Hide {
        rect: r,
        mode: Mode::Redact,
        strength: 0.0,
        outline: Outline::Rect,
        color: black.with_alpha(0.3).unwrap(),
    });
    // A blur and a pixelate overlapping it must not pull the hidden pixels out either.
    let items = [
        hide(Mode::Blur, rect(5.0, 5.0, 40.0, 30.0), Outline::Rect, 100.0),
        redact,
        hide(
            Mode::Pixelate,
            rect(40.0, 20.0, 30.0, 25.0),
            Outline::Ellipse,
            60.0,
        ),
    ];
    let crops = [
        None,
        Some(PixelRect {
            x: 20,
            y: 5,
            width: 50,
            height: 40,
        }),
    ];
    for scale in [0.5, 1.0, 2.0, 0.37, 3.0] {
        for crop in crops {
            for rotation in 0..4 {
                let o = Opts {
                    crop,
                    rotation,
                    scale,
                    ..Opts::default()
                };
                // The source alone shows the marked pixels, so the check can see them.
                assert!(leaks(&render(&shot, &[], &o)) > 0);
                let out = render(&shot, &items, &o);
                assert_eq!(
                    leaks(&out),
                    0,
                    "scale {scale}, crop {crop:?}, rotation {rotation}"
                );
            }
        }
    }
}

#[test]
fn a_redact_is_opaque_and_exact_at_1x() {
    let r = rect(17.3, 11.6, 41.2, 23.9);
    let shot = marked(80, 50, r);
    let items = [Item::Hide(Hide {
        rect: r,
        mode: Mode::Redact,
        strength: 0.0,
        outline: Outline::Rect,
        color: Color::from_rgba8(10, 20, 30, 1),
    })];
    let out = render(&shot, &items, &Opts::default());
    for y in 0..50 {
        for x in 0..80 {
            let under = shot.pixels()[((y * 80 + x) * 4 + 2) as usize] == 255;
            let want = if under {
                Color::from_rgba8(10, 20, 30, 255)
            } else {
                shot.pixel(x, y).unwrap()
            };
            assert_eq!(out.pixel(x, y), Some(want), "({x}, {y})");
        }
    }
}

#[test]
fn an_ellipse_redact_hides_every_pixel_inside_it() {
    let r = rect(10.0, 8.0, 50.0, 30.0);
    let (a, b) = (25.0, 15.0);
    let mut px = Vec::new();
    for y in 0..46u32 {
        for x in 0..70u32 {
            let dx = (f64::from(x) + 0.5 - 35.0) / a;
            let dy = (f64::from(y) + 0.5 - 23.0) / b;
            let blue = if dx * dx + dy * dy <= 1.0 { 255 } else { 0 };
            px.extend_from_slice(&[(x * 3) as u8, (y * 5) as u8, blue, 255]);
        }
    }
    let shot = RgbaImage::new(70, 46, px).unwrap();
    let items = [Item::Hide(Hide {
        rect: r,
        mode: Mode::Redact,
        strength: 0.0,
        outline: Outline::Ellipse,
        color: Color::from_rgba8(0, 0, 0, 255),
    })];
    // The source alone shows the marked pixels, so the check can see them.
    assert!(leaks(&render(&shot, &[], &Opts::default())) > 0);
    for scale in [0.5, 1.0, 2.0] {
        let o = Opts {
            scale,
            ..Opts::default()
        };
        assert_eq!(leaks(&render(&shot, &items, &o)), 0, "scale {scale}");
    }
}

#[test]
fn exact_1x_bytes_never_come_back_from_under_a_redact() {
    // Translucent (1, 1, 1, a) premultiplies to (0, 0, 0, a), which is also what a black
    // redact gives where a rounded frame corner leaves it with coverage a. Whichever a the
    // corner pixels get, the 1x export must not bring back the original (1, 1, 1) bytes.
    let frame = Frame {
        background: Background::None,
        radius: 9.0,
        ..Frame::default()
    };
    let items = [Item::Hide(Hide {
        rect: rect(0.0, 0.0, 24.0, 24.0),
        mode: Mode::Redact,
        strength: 0.0,
        outline: Outline::Rect,
        color: Color::from_rgba8(0, 0, 0, 255),
    })];
    let mut corners = 0;
    for a in 1..=127u8 {
        let shot = RgbaImage::new(24, 24, [1, 1, 1, a].repeat(24 * 24)).unwrap();
        let o = Opts {
            frame: frame.clone(),
            ..Opts::default()
        };
        let out = render(&shot, &items, &o);
        for p in out.pixels().as_chunks::<4>().0 {
            assert_eq!(p[..3], [0, 0, 0], "alpha {a}: {p:?}");
            corners += usize::from(p[3] == a);
        }
    }
    // Some corner pixel did land on the source's alpha, so the case was exercised.
    assert!(corners > 0);
}

#[test]
fn a_shaped_pixelate_averages_only_what_it_covers() {
    // Grey, with white in the rect's corners, which an ellipse leaves uncovered.
    let mut px = Vec::new();
    for y in 0..40u32 {
        for x in 0..40u32 {
            let corner = !(2..38).contains(&x) && !(2..38).contains(&y);
            px.extend_from_slice(&if corner {
                [255; 4]
            } else {
                [100, 100, 100, 255]
            });
        }
    }
    let shot = RgbaImage::new(40, 40, px).unwrap();
    for outline in [Outline::Ellipse, Outline::Rounded] {
        // Strength 100 is one 40 px block over the whole rect.
        let items = [hide(
            Mode::Pixelate,
            rect(0.0, 0.0, 40.0, 40.0),
            outline,
            100.0,
        )];
        let out = render(&shot, &items, &Opts::default());
        assert_eq!(
            out.pixel(20, 20),
            Some(Color::from_rgba8(100, 100, 100, 255)),
            "{outline:?}"
        );
    }
}

/// The standard deviation of the luminance over `out`'s pixels in `r` (output pixels).
fn luma_std_dev(out: &Pixmap, r: (u32, u32, u32, u32)) -> f64 {
    let mut v = Vec::new();
    for y in r.1..r.3 {
        for x in r.0..r.2 {
            let p = out.pixel(x, y).unwrap();
            v.push(
                0.299 * f64::from(p.red())
                    + 0.587 * f64::from(p.green())
                    + 0.114 * f64::from(p.blue()),
            );
        }
    }
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    (v.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
}

#[test]
fn a_full_strength_blur_leaves_no_readable_text() {
    // Text only, no color band, over the whole area.
    let shot = text_shot(300, 230);
    let area = (40, 40, 260, 160);
    let before = luma_std_dev(&render_pixmap(&shot, &[], &Opts::default()), area);
    let items = [hide(
        Mode::Blur,
        rect(20.0, 20.0, 260.0, 160.0),
        Outline::Rect,
        100.0,
    )];
    for scale in [0.5, 1.0, 2.0] {
        let o = Opts {
            scale,
            ..Opts::default()
        };
        let out = render_pixmap(&shot, &items, &o);
        let s = |v: u32| (f64::from(v) * scale) as u32;
        let after = luma_std_dev(&out, (s(area.0), s(area.1), s(area.2), s(area.3)));
        // The text has a contrast near 100; what is left is a faint, smooth mottle.
        assert!(before > 80.0, "{before}");
        assert!(after < 8.0, "scale {scale}: {after}");
    }
}

/// `out`'s pixels in the `w` by `h` box at `(x, y)`, row by row.
fn window(out: &Pixmap, x: u32, y: u32, w: u32, h: u32) -> Vec<[u8; 4]> {
    let mut v = Vec::new();
    for yy in y..y + h {
        for xx in x..x + w {
            let p = out.pixel(xx, yy).unwrap();
            v.push([p.red(), p.green(), p.blue(), p.alpha()]);
        }
    }
    v
}

#[test]
fn moving_a_hide_keeps_it_correct() {
    // Tile a 56 px square of text, so moving by whole tiles lands on the same pixels. Both
    // spots stay over 3 blur radii from the image edge.
    let tile = text_shot(56, 56);
    let (w, h) = (336u32, 280u32);
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            px.extend_from_slice(&tile.pixel(x % 56, y % 56).unwrap().to_rgba8());
        }
    }
    let shot = RgbaImage::new(w, h, px).unwrap();
    let (dx, dy) = (112u32, 56u32);
    for (mode, strength) in [(Mode::Blur, 60.0), (Mode::Pixelate, 40.0)] {
        let at = |x: f64, y: f64| {
            [hide(
                mode,
                rect(x, y, 80.0, 60.0),
                Outline::Rounded,
                strength,
            )]
        };
        let a = render_pixmap(&shot, &at(60.0, 70.0), &Opts::default());
        let b = render_pixmap(
            &shot,
            &at(60.0 + f64::from(dx), 70.0 + f64::from(dy)),
            &Opts::default(),
        );
        assert_eq!(
            window(&a, 60, 70, 80, 60),
            window(&b, 60 + dx, 70 + dy, 80, 60),
            "{mode:?}"
        );
        // And the place it left shows the source again.
        assert_eq!(
            window(&b, 60, 70, 80, 60),
            window(&render_pixmap(&shot, &[], &Opts::default()), 60, 70, 80, 60)
        );
    }
}

#[test]
fn changing_the_frame_keeps_a_hide_in_place() {
    let shot = text_shot(200, 120);
    let items = [
        hide(
            Mode::Blur,
            rect(10.0, 10.0, 60.0, 50.0),
            Outline::Ellipse,
            70.0,
        ),
        hide(
            Mode::Pixelate,
            rect(80.0, 20.0, 50.0, 60.0),
            Outline::Rect,
            50.0,
        ),
        hide(
            Mode::Redact,
            rect(140.0, 30.0, 40.0, 40.0),
            Outline::Rounded,
            0.0,
        ),
    ];
    let bare = render_pixmap(&shot, &items, &Opts::default());
    let framed = Opts {
        frame: Frame {
            background: Background::Solid(Color::from_rgba8(240, 200, 120, 255)),
            // 20% of the 120 px side: 24 px.
            padding: 20.0,
            ..Frame::default()
        },
        ..Opts::default()
    };
    let out = render_pixmap(&shot, &items, &framed);
    assert_eq!(
        window(&bare, 0, 0, 200, 120),
        window(&out, 24, 24, 200, 120)
    );
}

#[test]
fn a_hide_is_clipped_to_the_crop_and_never_reads_past_it() {
    // Bright red outside the crop, grey inside.
    let mut px = Vec::new();
    for y in 0..100u32 {
        for x in 0..100u32 {
            let inside = (20..80).contains(&x) && (20..80).contains(&y);
            px.extend_from_slice(&if inside {
                [128, 128, 128, 255]
            } else {
                [255, 0, 0, 255]
            });
        }
    }
    let shot = RgbaImage::new(100, 100, px).unwrap();
    let crop = Some(PixelRect {
        x: 20,
        y: 20,
        width: 60,
        height: 60,
    });
    let bg = Color::from_rgba8(0, 90, 0, 255);
    let o = Opts {
        frame: Frame {
            background: Background::Solid(bg),
            // A sixth of the 60 px side: 10 px.
            padding: 50.0 / 3.0,
            ..Frame::default()
        },
        crop,
        ..Opts::default()
    };
    // Each hide reaches past the crop into the cut-away red.
    for mode in [Mode::Blur, Mode::Pixelate, Mode::Redact] {
        let items = [hide(
            mode,
            rect(0.0, 0.0, 50.0, 100.0),
            Outline::Rect,
            100.0,
        )];
        let out = render(&shot, &items, &o);
        for y in 0..80 {
            for x in 0..80 {
                let p = out.pixel(x, y).unwrap().to_rgba8();
                let in_shot = (10..70).contains(&x) && (10..70).contains(&y);
                if in_shot {
                    assert!(p[0] < 200 || p[1] > 50, "{mode:?} red at ({x}, {y}): {p:?}");
                } else {
                    assert_eq!(p, bg.to_rgba8(), "{mode:?} outside the shot at ({x}, {y})");
                }
            }
        }
    }
}

#[test]
fn a_hide_outside_the_export_crop_draws_nothing_there() {
    let shot = text_shot(120, 80);
    let o = Opts {
        export_crop: Some(PixelRect {
            x: 60,
            y: 0,
            width: 60,
            height: 80,
        }),
        ..Opts::default()
    };
    let items = [hide(
        Mode::Pixelate,
        rect(0.0, 0.0, 50.0, 80.0),
        Outline::Rect,
        100.0,
    )];
    assert_eq!(render(&shot, &items, &o), render(&shot, &[], &o));
}

#[test]
fn a_bad_strength_is_refused() {
    let shot = text_shot(40, 40);
    for s in [-1.0, 100.5, f64::NAN] {
        for mode in [Mode::Blur, Mode::Pixelate] {
            let items = [hide(mode, rect(0.0, 0.0, 10.0, 10.0), Outline::Rect, s)];
            let o = Opts::default();
            let err = Renderer::new()
                .render(&scene(&shot, &items, &o), 1.0)
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::BadParams);
        }
        // Redact ignores strength.
        let items = [hide(
            Mode::Redact,
            rect(0.0, 0.0, 10.0, 10.0),
            Outline::Rect,
            s,
        )];
        let o = Opts::default();
        assert!(
            Renderer::new()
                .render(&scene(&shot, &items, &o), 1.0)
                .is_ok()
        );
    }
}

#[test]
fn a_hide_keeps_the_frame_s_rounded_corners() {
    let shot = text_shot(60, 60);
    let o = Opts {
        frame: Frame {
            background: Background::None,
            radius: 12.0,
            ..Frame::default()
        },
        ..Opts::default()
    };
    for mode in [Mode::Blur, Mode::Pixelate, Mode::Redact] {
        let items = [hide(mode, rect(0.0, 0.0, 60.0, 60.0), Outline::Rect, 50.0)];
        let out = render(&shot, &items, &o);
        assert_eq!(out.pixel(0, 0).unwrap().a(), 0.0, "{mode:?}");
        assert_eq!(out.pixel(30, 30).unwrap().a(), 1.0, "{mode:?}");
    }
}
