//! Strokes and shapes: fingerprints for each kind and each arrow option, plus scaling, the
//! shared arrow path, and invalid widths.

use shade_core::arrow::Route;
use shade_core::{Color, ErrorCode, Point, Rect, RgbaImage};
use shade_render::frame::{Background, Frame};
use shade_render::shapes::{Dash, Heads, LineStyle, Shape, ShapeStyle};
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

/// A `w` by `h` light grey screenshot with a dark band through the middle, so translucency,
/// outlines and shadows show against both.
fn shot(w: u32, h: u32) -> RgbaImage {
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for _ in 0..w {
            let c = if (h / 2 - 12..h / 2 + 12).contains(&y) {
                [50, 55, 65, 255]
            } else {
                [238, 238, 238, 255]
            };
            px.extend_from_slice(&c);
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

fn render_at(source: &RgbaImage, shapes: Vec<Shape>, scale: f64) -> Pixmap {
    let frame = Frame {
        background: Background::None,
        ..Frame::default()
    };
    let items: Vec<Item> = shapes.into_iter().map(Item::Shape).collect();
    let scene = Scene {
        source,
        crop: None,
        rotation: 0,
        frame: &frame,
        export_crop: None,
        items: &items,
    };
    Renderer::new().render_pixmap(&scene, scale).unwrap()
}

fn render(w: u32, h: u32, shapes: Vec<Shape>) -> Pixmap {
    render_at(&shot(w, h), shapes, 1.0)
}

fn line(width: f64) -> LineStyle {
    LineStyle {
        color: red(),
        width,
        dash: Dash::Solid,
        outline: false,
        shadow: false,
    }
}

fn wave(x0: f64, y0: f64) -> Vec<Point> {
    (0..=40)
        .map(|i| {
            let t = f64::from(i) / 40.0;
            pt(
                x0 + t * 200.0,
                y0 + (t * std::f64::consts::TAU).sin() * 18.0,
            )
        })
        .collect()
}

fn px(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let c = p.pixel(x, y).unwrap();
    [c.red(), c.green(), c.blue(), c.alpha()]
}

#[test]
fn pen_and_highlighter_match_their_fingerprint() {
    let p = render(
        240,
        160,
        vec![
            Shape::Pen {
                points: wave(20.0, 30.0),
                color: red(),
                width: 4.0,
            },
            // One point is a dot.
            Shape::Pen {
                points: vec![pt(225.0, 30.0)],
                color: rgba(40, 90, 220, 255),
                width: 8.0,
            },
            // A highlighter that doubles back: one path, so its overlap does not darken.
            Shape::Highlighter {
                points: vec![pt(20.0, 80.0), pt(220.0, 80.0), pt(120.0, 86.0)],
                color: rgba(255, 214, 0, 102),
                width: 20.0,
            },
            Shape::Highlighter {
                points: wave(20.0, 130.0),
                color: rgba(80, 220, 120, 102),
                width: 14.0,
            },
        ],
    );
    assert_fingerprint("shapes-pen-highlighter", &p);
    // The highlighter's overlap is the same color as its single pass.
    assert_eq!(px(&p, 140, 81), px(&p, 60, 81));
}

#[test]
fn arrows_match_their_fingerprint() {
    // One row per option: heads, dashes, routes, then outline and shadow.
    let mut shapes = Vec::new();
    let mut y = 20.0;
    let mut row = |shapes: &mut Vec<Shape>, style: LineStyle, heads: Heads| {
        shapes.push(Shape::Arrow {
            start: pt(20.0, y),
            end: pt(150.0, y),
            control: None,
            style,
            heads,
            route: Route::Straight,
        });
        y += 22.0;
    };
    row(&mut shapes, line(4.0), Heads::None);
    row(&mut shapes, line(4.0), Heads::End);
    row(&mut shapes, line(4.0), Heads::Both);
    row(
        &mut shapes,
        LineStyle {
            dash: Dash::Dashed,
            ..line(4.0)
        },
        Heads::End,
    );
    row(
        &mut shapes,
        LineStyle {
            dash: Dash::Dotted,
            ..line(4.0)
        },
        Heads::End,
    );
    row(&mut shapes, line(1.0), Heads::End);
    row(&mut shapes, line(8.0), Heads::End);
    // Routes on the right.
    shapes.push(Shape::Arrow {
        start: pt(180.0, 60.0),
        end: pt(300.0, 60.0),
        control: None,
        style: line(4.0),
        heads: Heads::End,
        route: Route::Curved,
    });
    shapes.push(Shape::Arrow {
        start: pt(180.0, 110.0),
        end: pt(300.0, 70.0),
        control: Some(pt(230.0, 140.0)),
        style: line(4.0),
        heads: Heads::Both,
        route: Route::Curved,
    });
    shapes.push(Shape::Arrow {
        start: pt(180.0, 150.0),
        end: pt(300.0, 200.0),
        control: None,
        style: line(4.0),
        heads: Heads::End,
        route: Route::Elbow,
    });
    // Outline and shadow, across the dark band and the light ground.
    shapes.push(Shape::Arrow {
        start: pt(20.0, 230.0),
        end: pt(150.0, 160.0),
        control: None,
        style: LineStyle {
            outline: true,
            ..line(5.0)
        },
        heads: Heads::End,
        route: Route::Straight,
    });
    shapes.push(Shape::Arrow {
        start: pt(40.0, 250.0),
        end: pt(300.0, 250.0),
        control: None,
        style: LineStyle {
            shadow: true,
            ..line(5.0)
        },
        heads: Heads::End,
        route: Route::Straight,
    });
    shapes.push(Shape::Arrow {
        start: pt(180.0, 230.0),
        end: pt(300.0, 140.0),
        control: None,
        style: LineStyle {
            color: rgba(255, 255, 255, 255),
            outline: true,
            shadow: true,
            dash: Dash::Dashed,
            ..line(5.0)
        },
        heads: Heads::Both,
        route: Route::Straight,
    });
    shapes.push(Shape::Line {
        start: pt(20.0, 275.0),
        end: pt(300.0, 275.0),
        style: LineStyle {
            dash: Dash::Dashed,
            outline: true,
            ..line(3.0)
        },
    });
    // A wide elbow whose last segment is shorter than the head: the head stays on the bend.
    shapes.push(Shape::Arrow {
        start: pt(20.0, 295.0),
        end: pt(300.0, 320.0),
        control: Some(pt(288.0, 300.0)),
        style: line(10.0),
        heads: Heads::End,
        route: Route::Elbow,
    });
    let p = render(320, 340, shapes);
    assert_fingerprint("shapes-arrows", &p);
}

#[test]
fn rects_and_ovals_match_their_fingerprint() {
    let r = |x: f64, y: f64, w: f64, h: f64| Rect::new(x, y, w, h).unwrap();
    let style = |dash: Dash, fill: Option<Color>| ShapeStyle {
        color: red(),
        width: 4.0,
        dash,
        fill,
    };
    let p = render(
        300,
        200,
        vec![
            Shape::Rect {
                rect: r(15.0, 15.0, 80.0, 60.0),
                style: style(Dash::Solid, None),
                radius: 0.0,
            },
            Shape::Rect {
                rect: r(110.0, 15.0, 80.0, 60.0),
                style: style(Dash::Dashed, Some(rgba(40, 90, 220, 120))),
                radius: 12.0,
            },
            // A radius past half the side is clamped to a pill.
            Shape::Rect {
                rect: r(205.0, 15.0, 80.0, 60.0),
                style: style(Dash::Dotted, Some(rgba(255, 214, 0, 255))),
                radius: 500.0,
            },
            Shape::Oval {
                rect: r(15.0, 110.0, 80.0, 70.0),
                style: style(Dash::Solid, None),
            },
            Shape::Oval {
                rect: r(110.0, 110.0, 80.0, 70.0),
                style: style(Dash::Dashed, Some(rgba(80, 220, 120, 160))),
            },
            // Width 0 is a fill alone.
            Shape::Oval {
                rect: r(205.0, 110.0, 80.0, 70.0),
                style: ShapeStyle {
                    width: 0.0,
                    ..style(Dash::Solid, Some(rgba(40, 90, 220, 255)))
                },
            },
        ],
    );
    assert_fingerprint("shapes-rect-oval", &p);
    // An unfilled rectangle leaves its inside untouched; a filled one covers it.
    assert_eq!(px(&p, 55, 30), [238, 238, 238, 255]);
    assert_ne!(px(&p, 150, 30), [238, 238, 238, 255]);
}

#[test]
fn widths_and_geometry_scale_with_the_render() {
    let source = shot(100, 60);
    let shapes = || {
        vec![Shape::Line {
            start: pt(10.0, 10.0),
            end: pt(90.0, 10.0),
            style: line(4.0),
        }]
    };
    let one = render_at(&source, shapes(), 1.0);
    let two = render_at(&source, shapes(), 2.0);
    assert_eq!((two.width(), two.height()), (200, 120));
    let red_rows = |p: &Pixmap, x: u32| {
        (0..p.height())
            .filter(|&y| {
                let c = p.pixel(x, y).unwrap();
                c.red() > 200 && c.green() < 100
            })
            .count()
    };
    assert_eq!(red_rows(&one, 50), 4);
    assert_eq!(red_rows(&two, 100), 8);
}

#[test]
fn the_arrow_follows_the_shared_path() {
    // An elbow bent at x = 30 runs down that column: the pixel at its middle is red, the
    // straight diagonal's middle is not.
    let p = render(
        120,
        120,
        vec![Shape::Arrow {
            start: pt(10.0, 10.0),
            end: pt(110.0, 110.0),
            control: Some(pt(30.0, 0.0)),
            style: line(4.0),
            heads: Heads::None,
            route: Route::Elbow,
        }],
    );
    let path = shade_core::arrow::path(
        pt(10.0, 10.0),
        pt(110.0, 110.0),
        Some(pt(30.0, 0.0)),
        Route::Elbow,
    );
    assert_eq!(path[1], pt(30.0, 10.0));
    let c = px(&p, 30, 60);
    assert!(c[0] > 200 && c[1] < 100, "{c:?}");
    // The dark band is untouched there.
    assert_eq!(px(&p, 60, 60), [50, 55, 65, 255]);
}

#[test]
fn a_bad_width_is_refused() {
    let source = shot(40, 40);
    let frame = Frame::default();
    for width in [-1.0, f64::NAN, f64::INFINITY] {
        let items = [Item::Shape(Shape::Pen {
            points: vec![pt(1.0, 1.0), pt(5.0, 5.0)],
            color: red(),
            width,
        })];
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
fn a_shadow_outside_an_export_crop_still_casts_into_it() {
    use shade_core::geometry::PixelRect;
    let source = shot(120, 80);
    let frame = Frame::default();
    let items = [Item::Shape(Shape::Line {
        start: pt(10.0, 20.0),
        end: pt(110.0, 20.0),
        style: LineStyle {
            shadow: true,
            ..line(12.0)
        },
    })];
    let scene = |export_crop| Scene {
        source: &source,
        crop: None,
        rotation: 0,
        frame: &frame,
        export_crop,
        items: &items,
    };
    let full = Renderer::new().render_pixmap(&scene(None), 1.0).unwrap();
    // The crop starts just below the stroke, where only its shadow reaches.
    let crop = PixelRect {
        x: 0,
        y: 27,
        width: 120,
        height: 30,
    };
    let part = Renderer::new()
        .render_pixmap(&scene(Some(crop)), 1.0)
        .unwrap();
    for y in 0..crop.height {
        for x in 0..crop.width {
            assert_eq!(
                part.pixel(x, y),
                full.pixel(x, y + crop.y as u32),
                "({x}, {y})"
            );
        }
    }
    // And the shadow does reach it.
    assert_ne!(px(&part, 60, 1), [238, 238, 238, 255]);
}
