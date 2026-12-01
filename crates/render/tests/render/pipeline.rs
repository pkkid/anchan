//! The pipeline's split render: a [`Renderer::base`] reused across annotation edits, through
//! [`Renderer::render_on`], gives exactly the pixels of a whole [`Renderer::render_pixmap`],
//! translucent source pixels and redacts included. A renderer kept across those edits reuses
//! the patches of hides that did not change, with the same pixels.

use shade_core::{Color, Point, Rect, RgbaImage};
use shade_render::frame::{Background, Frame, Shadow};
use shade_render::hide::{Hide, Mode, Outline};
use shade_render::shapes::Shape;
use shade_render::{Item, Pixmap, Renderer, Scene};

/// A 40 x 30 source whose left half is translucent.
fn source() -> RgbaImage {
    let mut px = Vec::new();
    for y in 0..30u32 {
        for x in 0..40u32 {
            let a = if x < 20 { 90 + (y * 3) as u8 } else { 255 };
            px.extend_from_slice(&[(x * 6) as u8, (y * 8) as u8, 140, a]);
        }
    }
    RgbaImage::new(40, 30, px).unwrap()
}

fn pen(dx: f64) -> Item {
    Item::Shape(Shape::Pen {
        points: (0..8)
            .map(|i| {
                Point::new(2.0 + dx + f64::from(i) * 4.0, 5.0 + f64::from(i % 3) * 6.0).unwrap()
            })
            .collect(),
        color: Color::from_rgba8(220, 30, 30, 200),
        width: 3.0,
    })
}

fn hide(mode: Mode, x: f64) -> Item {
    Item::Hide(Hide {
        rect: Rect::new(x, 8.0, 12.0, 10.0).unwrap(),
        mode,
        strength: 60.0,
        outline: Outline::Rect,
        color: Color::from_rgba8(10, 10, 10, 255),
    })
}

#[test]
fn a_reused_base_renders_the_same_pixels_as_a_whole_render() {
    let source = source();
    let frame = Frame {
        background: Background::Solid(Color::from_rgba8(30, 90, 200, 160)),
        padding: 6.0,
        radius: 5.0,
        shadow: Shadow {
            size: 8.0,
            offset: 2.0,
            opacity: 0.5,
        },
        ..Frame::default()
    };
    let redact = hide(Mode::Redact, 24.0);
    for scale in [1.0, 0.5, 2.25] {
        // One base, drawn with the first set of annotations, for every edit after it.
        let first = [redact.clone(), hide(Mode::Blur, 18.0), pen(0.0)];
        let base = Renderer::base(
            &Scene {
                source: &source,
                crop: None,
                rotation: 1,
                frame: &frame,
                export_crop: None,
                items: &first,
            },
            scale,
        )
        .unwrap();
        // Kept across every edit below, as the stage's preview keeps it.
        let mut kept = Renderer::new();
        let mut scene = |items: &[Item]| -> (Pixmap, Pixmap, Pixmap, Pixmap) {
            let scene = Scene {
                source: &source,
                crop: None,
                rotation: 1,
                frame: &frame,
                export_crop: None,
                items,
            };
            let whole = Renderer::new().render_pixmap(&scene, scale).unwrap();
            let mut fresh = Pixmap::new(1, 1).unwrap();
            let mut r = Renderer::new();
            r.render_on(&mut fresh, &base, &scene).unwrap();
            // Reused: drawn over an old frame's pixels of the same size.
            let mut reused = whole.clone();
            reused.fill(tiny_skia::Color::from_rgba8(1, 2, 3, 4));
            r.render_on(&mut reused, &base, &scene).unwrap();
            let mut patched = Pixmap::new(1, 1).unwrap();
            kept.render_on(&mut patched, &base, &scene).unwrap();
            (whole, fresh, reused, patched)
        };
        // The redact stays put (it is in the base); the pen and the blur move, and the
        // pixelate and the second blur stay (their patches are reused), then go and come back.
        for (dx, still) in [(0.0, true), (3.0, true), (3.0, false), (7.5, true)] {
            let mut items = vec![redact.clone(), hide(Mode::Blur, 18.0 + dx), pen(dx)];
            if still {
                items.push(hide(Mode::Pixelate, 2.0));
                items.push(hide(Mode::Blur, 26.0));
            }
            let (whole, fresh, reused, patched) = scene(&items);
            assert!(whole.data() == fresh.data(), "fresh at {scale} {dx}");
            assert!(whole.data() == reused.data(), "reused at {scale} {dx}");
            assert!(
                whole.data() == patched.data(),
                "patched at {scale} {dx} {still}"
            );
        }
    }
}
