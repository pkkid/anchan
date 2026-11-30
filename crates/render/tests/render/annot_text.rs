//! Text annotations and number badges: fingerprints for each background and for badges before
//! and after one is removed, plus scaling, rotation, opacity and invalid sizes.

use shade_core::{Color, ErrorCode, Point, RgbaImage};
use shade_render::annot_text::{Text, TextBackground};
use shade_render::frame::{Background, Frame};
use shade_render::text::{Align, Family, TextStyle};
use shade_render::{Item, Renderer, Scene};
use tiny_skia::Pixmap;

use crate::support::assert_fingerprint;

fn pt(x: f64, y: f64) -> Point {
    Point::new(x, y).unwrap()
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

fn red() -> Color {
    rgba(230, 40, 50, 255)
}

/// A light grey screenshot with a dark band through the middle, so backgrounds and outlines
/// show against both.
fn shot(w: u32, h: u32) -> RgbaImage {
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let c = if (w / 2..w / 2 + 40).contains(&x) {
                [50, 55, 65, 255]
            } else if y < 2 {
                [200, 200, 210, 255]
            } else {
                [238, 238, 238, 255]
            };
            px.extend_from_slice(&c);
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

fn render_with(source: &RgbaImage, items: &[Item], scale: f64, rotation: u8) -> Pixmap {
    let frame = Frame {
        background: Background::None,
        ..Frame::default()
    };
    let scene = Scene {
        source,
        crop: None,
        rotation,
        frame: &frame,
        export_crop: None,
        items,
    };
    Renderer::new().render_pixmap(&scene, scale).unwrap()
}

fn style(size: f32) -> TextStyle {
    TextStyle {
        size,
        color: red(),
        ..TextStyle::default()
    }
}

fn text(x: f64, y: f64, s: &str, style: TextStyle, background: TextBackground) -> Item {
    Item::Text(Text::Text {
        origin: pt(x, y),
        text: s.into(),
        style,
        background,
        background_color: Color::WHITE,
        background_opacity: 1.0,
    })
}

/// Badges at `centers`, numbered by their position among them, as the document numbers them.
fn badges(centers: &[(f64, f64)]) -> Vec<Item> {
    centers
        .iter()
        .enumerate()
        .map(|(i, &(x, y))| {
            Item::Text(Text::Number {
                center: pt(x, y),
                number: i + 1,
                diameter: 32.0,
                color: red(),
                text_color: Color::WHITE,
            })
        })
        .collect()
}

fn px(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let c = p.pixel(x, y).unwrap();
    [c.red(), c.green(), c.blue(), c.alpha()]
}

/// Pixels of `p` within `(x0, y0)..(x1, y1)` whose color is close to `c`.
fn count_near(p: &Pixmap, (x0, y0, x1, y1): (u32, u32, u32, u32), c: [u8; 3]) -> usize {
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let [r, g, b, _] = px(p, x, y);
            if r.abs_diff(c[0]) < 40 && g.abs_diff(c[1]) < 40 && b.abs_diff(c[2]) < 40 {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn each_background_matches_its_fingerprint() {
    let dark = rgba(30, 32, 40, 255);
    let items = vec![
        text(10.0, 10.0, "None: Shade", style(22.0), TextBackground::None),
        text(
            24.0,
            50.0,
            "Pill background",
            style(22.0),
            TextBackground::Pill,
        ),
        text(
            24.0,
            96.0,
            "Box, radius 6",
            style(22.0),
            TextBackground::Box { radius: 6.0 },
        ),
        text(
            24.0,
            142.0,
            "Square box",
            style(22.0),
            TextBackground::Box { radius: 0.0 },
        ),
        // White text with a dark outline, readable on both grounds.
        Item::Text(Text::Text {
            origin: pt(12.0, 186.0),
            text: "Outline across the band".into(),
            style: TextStyle {
                bold: true,
                color: Color::WHITE,
                ..style(24.0)
            },
            background: TextBackground::Outline,
            background_color: dark,
            background_opacity: 1.0,
        }),
        // A translucent dark pill: the band shows through it.
        Item::Text(Text::Text {
            origin: pt(160.0, 232.0),
            text: "Half pill".into(),
            style: TextStyle {
                color: Color::WHITE,
                ..style(18.0)
            },
            background: TextBackground::Pill,
            background_color: dark,
            background_opacity: 0.5,
        }),
        // Multi-line, centered, italic, mono, in a box.
        text(
            16.0,
            232.0,
            "Two lines\ncentered",
            TextStyle {
                italic: true,
                align: Align::Center,
                ..style(16.0)
            },
            TextBackground::Box { radius: 4.0 },
        ),
        text(
            200.0,
            10.0,
            "mono\nright",
            TextStyle {
                family: Family::Mono,
                align: Align::Right,
                ..style(16.0)
            },
            TextBackground::None,
        ),
    ];
    let p = render_with(&shot(320, 290), &items, 1.0, 0);
    assert_fingerprint("text-backgrounds", &p);
    // The pill's padding is white, left of the text box; bare text has none.
    assert_eq!(px(&p, 18, 62), [255, 255, 255, 255]);
    assert_eq!(px(&p, 6, 20), [238, 238, 238, 255]);
    // The half-opacity dark pill over the dark band stays dark; over the light ground it is
    // midway between the two.
    let [r, ..] = px(&p, 158, 244);
    assert!((120..=150).contains(&r), "half pill over light: {r}");
}

#[test]
fn badges_renumber_when_one_is_removed() {
    // Top row: four badges. Bottom row: the same badges with the second one removed, so the
    // others renumber 1, 2, 3. Then two- and three-digit badges, shrunk to fit.
    let top = [(30.0, 30.0), (80.0, 30.0), (130.0, 30.0), (180.0, 30.0)];
    let mut items = badges(&top);
    let bottom: Vec<(f64, f64)> = [top[0], top[2], top[3]]
        .iter()
        .map(|&(x, y)| (x, y + 50.0))
        .collect();
    items.extend(badges(&bottom));
    for (number, x) in [(12, 230.0), (128, 280.0)] {
        items.push(Item::Text(Text::Number {
            center: pt(x, 55.0),
            number,
            diameter: 32.0,
            color: rgba(40, 90, 220, 255),
            text_color: Color::WHITE,
        }));
    }
    let p = render_with(&shot(310, 110), &items, 1.0, 0);
    assert_fingerprint("number-badges", &p);
    // The badge fill is solid at its center ring, and the digits are white inside it.
    assert_eq!(px(&p, 30, 30 - 14), [230, 40, 50, 255]);
    assert!(count_near(&p, (14, 14, 46, 46), [255, 255, 255]) > 15);
    // The badge at x 130 shows 3 on top and 2 below, so their digit pixels differ.
    let digit = |y: u32| {
        (118..142)
            .flat_map(|x| (y - 12..y + 12).map(move |y| (x, y)))
            .map(|(x, y)| px(&p, x, y)[1] > 200)
            .collect::<Vec<_>>()
    };
    assert_ne!(digit(30), digit(80));
}

#[test]
fn text_scales_with_the_render() {
    let items = [text(10.0, 10.0, "Scale", style(20.0), TextBackground::Pill)];
    let source = shot(120, 60);
    let ink = |p: &Pixmap| count_near(p, (0, 0, p.width(), p.height()), [255, 255, 255]);
    let one = render_with(&source, &items, 1.0, 0);
    let two = render_with(&source, &items, 2.0, 0);
    assert_eq!((two.width(), two.height()), (240, 120));
    let ratio = ink(&two) as f64 / ink(&one) as f64;
    assert!((3.5..=4.5).contains(&ratio), "pill area ratio {ratio}");
    // A preview small enough to put the font under a pixel draws nothing and does not fail.
    let tiny = render_with(&source, &items, 1.0 / 32.0, 0);
    assert_eq!(tiny.width(), 4);
}

#[test]
fn badges_turn_with_the_screenshot() {
    // A badge near the top-left of a 100x40 shot; one clockwise turn puts it at the top-right
    // of the 40x100 output.
    let items = badges(&[(20.0, 10.0)]);
    let p = render_with(&shot(100, 40), &items, 1.0, 1);
    assert_eq!((p.width(), p.height()), (40, 100));
    // (20, 10) in source maps to (40 - 10, 20) = (30, 20).
    assert_eq!(px(&p, 30, 20 - 14)[..3], [230, 40, 50]);
    assert_eq!(px(&p, 10, 95), [238, 238, 238, 255]);
}

#[test]
fn bad_sizes_are_refused() {
    let source = shot(40, 40);
    let frame = Frame::default();
    let bad = [
        text(0.0, 0.0, "x", style(f32::NAN), TextBackground::None),
        text(0.0, 0.0, "x", style(-1.0), TextBackground::None),
        Item::Text(Text::Number {
            center: pt(5.0, 5.0),
            number: 1,
            diameter: f64::INFINITY,
            color: red(),
            text_color: Color::WHITE,
        }),
    ];
    for item in bad {
        let items = [item];
        let scene = Scene {
            source: &source,
            crop: None,
            rotation: 0,
            frame: &frame,
            export_crop: None,
            items: &items,
        };
        let err = Renderer::new().render_pixmap(&scene, 1.0).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams);
    }
}

#[test]
fn italic_ink_past_the_text_box_is_kept() {
    let s = TextStyle {
        italic: true,
        ..style(40.0)
    };
    let width = shade_render::text::TextEngine::new()
        .layout("If", &s, None)
        .unwrap()
        .width();
    let items = [text(10.0, 10.0, "If", s, TextBackground::None)];
    let p = render_with(&shot(120, 80), &items, 1.0, 0);
    // The slanted f reaches past its advance, right of the text box.
    let right = 10 + width.ceil() as u32;
    assert!(count_near(&p, (right, 0, 120, 80), [230, 40, 50]) > 0);
}

#[test]
fn a_huge_annotation_draws_only_what_lands_on_the_render() {
    // Far more than the pixel limit if drawn whole; only its corner is on the render.
    let items = [text(
        -20.0,
        -20.0,
        &"W".repeat(400),
        style(2048.0),
        TextBackground::Box { radius: 0.0 },
    )];
    let p = render_with(&shot(100, 100), &items, 1.0, 0);
    assert_eq!(px(&p, 99, 99), [255, 255, 255, 255]);
    // Fully off the render: nothing to draw and no error.
    let off = [text(500.0, 500.0, "x", style(20.0), TextBackground::Pill)];
    let p = render_with(&shot(100, 100), &off, 1.0, 0);
    assert_eq!(px(&p, 99, 99), [238, 238, 238, 255]);
}

#[test]
fn an_outline_reaches_into_a_crop_from_glyphs_outside_it() {
    let source = shot(200, 120);
    let items = [Item::Text(Text::Text {
        origin: pt(20.0, 10.0),
        text: "I".into(),
        style: style(100.0),
        background: TextBackground::Outline,
        background_color: rgba(20, 20, 140, 255),
        background_opacity: 1.0,
    })];
    let frame = Frame {
        background: Background::None,
        ..Frame::default()
    };
    let render = |export_crop| {
        let scene = Scene {
            source: &source,
            crop: None,
            rotation: 0,
            frame: &frame,
            export_crop,
            items: &items,
        };
        Renderer::new().render_pixmap(&scene, 1.0).unwrap()
    };
    let full = render(None);
    // The first column right of the glyph's red ink: only the outline is there.
    let last_red = (0..200)
        .filter(|&x| count_near(&full, (x, 0, x + 1, 120), [230, 40, 50]) > 0)
        .max()
        .unwrap();
    let k = last_red + 2;
    assert!(count_near(&full, (k, 0, k + 1, 120), [20, 20, 140]) > 0);
    // A crop starting there shows the same outline, though its glyph is outside the crop.
    let crop = shade_core::geometry::PixelRect {
        x: k as i32,
        y: 0,
        width: 200 - k,
        height: 120,
    };
    let cropped = render(Some(crop));
    for y in 0..120 {
        for x in 0..4 {
            assert_eq!(px(&cropped, x, y), px(&full, x + k, y), "({x}, {y})");
        }
    }
}
