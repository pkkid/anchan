//! The number, hide and eyedropper tools, driven by synthetic events through a `Controller`
//! built with `tools::factory`.
#![cfg(test)]

use anchan_canvas::tools::{self, wheel_size};
use anchan_canvas::{Key, ToolId};
use anchan_core::{AnnotationId, Color, RgbaImage};
use anchan_doc::Shape;
use anchan_doc::style::{HideMode, ShapeStyle, StrokeStyle};
use serde_json::{Value, json};

use crate::support::{ALT, CTRL, NONE, Rig, SHIFT, cmd, p, pt, r, rect};

fn color(c: Color) -> Value {
    serde_json::to_value(c).unwrap()
}

#[test]
fn the_factory_builds_every_tool() {
    for id in ToolId::ALL {
        assert_eq!(tools::factory(id).id(), id);
    }
}

// Number

#[test]
fn a_number_click_adds_the_next_badge_where_it_is_released() {
    let mut rig = Rig::new(ToolId::Number);
    assert!(rig.down(50.0, 60.0, NONE).is_empty());
    assert!(rig.mv(52.0, 61.0, NONE).is_empty());
    assert!(rig.display().is_empty());
    assert_eq!(
        rig.up(52.0, 61.0, NONE),
        [cmd(
            "snap.annot.add",
            json!({ "kind": "number", "geometry": { "center": p(52.0, 61.0) } })
        )]
    );
    // The next click adds the next badge; the document numbers them.
    rig.click(100.0, 100.0);
    let ids: Vec<AnnotationId> = rig.doc.annotations().iter().map(|a| a.id).collect();
    assert_eq!(ids.len(), 2);
    assert_eq!(rig.doc.number_of(ids[0]), Some(1));
    assert_eq!(rig.doc.number_of(ids[1]), Some(2));
}

#[test]
fn esc_mid_press_places_no_number() {
    let mut rig = Rig::new(ToolId::Number);
    rig.down(50.0, 60.0, NONE);
    let (out, handled) = rig.key(Key::Escape, NONE);
    assert!(out.is_empty() && handled);
    assert!(rig.up(50.0, 60.0, NONE).is_empty());
    assert!(rig.doc.annotations().is_empty());
}

#[test]
fn the_wheel_sizes_the_number_badge() {
    let mut rig = Rig::new(ToolId::Number);
    let (out, handled) = rig.wheel(1.0, NONE);
    assert!(handled);
    let next = wheel_size(32.0, 1.0, 1.0, 2048.0);
    assert_eq!(next, 37.0);
    assert_eq!(
        out,
        [cmd(
            "snap.tool.style.set",
            json!({ "tool": "number", "style": { "size": next } })
        )]
    );
    rig.style = Some(
        json!({ "color": color(Color::BLACK), "text_color": color(Color::WHITE), "size": 2048.0 }),
    );
    let (out, handled) = rig.wheel(1.0, NONE);
    assert!(
        out.is_empty() && handled,
        "at the largest size nothing changes"
    );
}

#[test]
fn wheel_size_moves_at_least_a_pixel_and_stays_in_range() {
    assert_eq!(wheel_size(2.0, 1.0, 1.0, 100.0), 3.0);
    assert_eq!(wheel_size(2.0, -1.0, 1.0, 100.0), 1.0);
    assert_eq!(wheel_size(1.0, -5.0, 1.0, 100.0), 1.0);
    assert_eq!(wheel_size(90.0, 3.0, 1.0, 100.0), 100.0);
}

// Hide

#[test]
fn a_hide_drag_previews_the_region_and_adds_it_on_release() {
    let mut rig = Rig::new(ToolId::Hide);
    rig.style = Some(
        json!({ "mode": "redact", "strength": 50.0, "shape": "ellipse", "color": color(Color::BLACK) }),
    );
    rig.down(10.0, 20.0, NONE);
    assert_eq!(rig.preview(), None, "no preview before the drag threshold");
    rig.mv(60.0, 50.0, NONE);
    let Some(Shape::Hide { rect: got, style }) = rig.preview() else {
        panic!("a hide preview");
    };
    assert_eq!(got, rect(10.0, 20.0, 50.0, 30.0));
    assert_eq!(style.mode, HideMode::Redact);
    assert_eq!(
        rig.up(60.0, 50.0, NONE),
        [cmd(
            "snap.annot.add",
            json!({ "kind": "hide", "geometry": { "rect": r(10.0, 20.0, 50.0, 30.0) } })
        )]
    );
    assert_eq!(rig.preview(), None);
}

#[test]
fn hide_shift_squares_and_alt_draws_from_the_center() {
    let mut rig = Rig::new(ToolId::Hide);
    let out = rig.drag((100.0, 100.0), (140.0, 120.0), SHIFT);
    assert_eq!(
        out[0]["params"]["geometry"]["rect"],
        r(100.0, 100.0, 40.0, 40.0)
    );
    let out = rig.drag((100.0, 100.0), (140.0, 120.0), ALT);
    assert_eq!(
        out[0]["params"]["geometry"]["rect"],
        r(60.0, 80.0, 80.0, 40.0)
    );
}

#[test]
fn a_hide_click_or_esc_adds_nothing() {
    let mut rig = Rig::new(ToolId::Hide);
    assert!(rig.drag((10.0, 10.0), (11.0, 11.0), NONE).is_empty());
    rig.down(10.0, 10.0, NONE);
    rig.mv(80.0, 80.0, NONE);
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.preview(), None);
    assert!(rig.up(80.0, 80.0, NONE).is_empty());
    assert!(rig.doc.annotations().is_empty());
}

// Eyedropper

fn two_tone() -> RgbaImage {
    // Left half red, right half blue.
    let (w, h) = (20u32, 10u32);
    let mut px = Vec::new();
    for _ in 0..h {
        for x in 0..w {
            px.extend(if x < 10 {
                [200, 10, 20, 255]
            } else {
                [5, 6, 250, 255]
            });
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

#[test]
fn the_eyedropper_picks_into_the_previous_tool_keeping_its_alpha_and_returns() {
    let mut rig = Rig::with_image(ToolId::Eyedropper, two_tone());
    let hl = StrokeStyle::highlighter();
    rig.style = Some(json!({ "tool": "highlighter", "style": hl }));
    assert!(rig.down(3.5, 4.0, NONE).is_empty());
    let picked = Color::from_rgba8(200, 10, 20, 255)
        .with_alpha(hl.color.a())
        .unwrap();
    assert_eq!(
        rig.up(3.5, 4.0, NONE),
        [
            cmd(
                "snap.tool.style.set",
                json!({ "tool": "highlighter", "style": { "color": color(picked) } })
            ),
            cmd("snap.tool.set", json!({ "tool": "highlighter" })),
        ]
    );
    assert_eq!(rig.tool, ToolId::Highlighter);
}

#[test]
fn the_eyedropper_without_a_style_uses_the_built_in_alpha() {
    let mut rig = Rig::with_image(ToolId::Eyedropper, two_tone());
    rig.style = Some(json!({ "tool": "pen" }));
    let out = rig.click(15.0, 2.0);
    assert_eq!(
        out[0],
        cmd(
            "snap.tool.style.set",
            json!({ "tool": "pen", "style": { "color": color(Color::from_rgba8(5, 6, 250, 255)) } })
        )
    );
}

#[test]
fn the_eyedropper_recolors_the_selection_as_one_step() {
    let mut rig = Rig::with_image(ToolId::Eyedropper, two_tone());
    let hl = StrokeStyle::highlighter();
    let a = rig.add_shape(Shape::Highlighter {
        points: anchan_doc::Points::new(vec![pt(1.0, 1.0)]).unwrap(),
        style: hl,
    });
    let b = rig.add_shape(Shape::Rect {
        rect: rect(1.0, 1.0, 5.0, 5.0),
        style: ShapeStyle::default(),
    });
    rig.selection = vec![a, b];
    rig.style = Some(json!({ "tool": "select" }));
    let out = rig.click(12.0, 5.0);
    assert_eq!(out.len(), 3);
    let blue = Color::from_rgba8(5, 6, 250, 255);
    let key = out[0]["params"]["coalesce"].clone();
    assert!(key.as_str().unwrap().starts_with("canvas-pick-"));
    assert_eq!(
        out[0],
        cmd(
            "snap.annot.update",
            json!({ "ids": [a], "style": { "color": color(blue.with_alpha(hl.color.a()).unwrap()) }, "coalesce": key })
        )
    );
    assert_eq!(
        out[1],
        cmd(
            "snap.annot.update",
            json!({ "ids": [b], "style": { "color": color(blue) }, "coalesce": key })
        )
    );
    assert_eq!(out[2], cmd("snap.tool.set", json!({ "tool": "select" })));
    // The next pick is its own step.
    rig.tool = ToolId::Eyedropper;
    let again = rig.click(12.0, 5.0);
    assert_ne!(again[0]["params"]["coalesce"], key);
}

#[test]
fn the_eyedropper_off_the_image_or_without_a_target_changes_no_style() {
    let mut rig = Rig::with_image(ToolId::Eyedropper, two_tone());
    rig.style = Some(json!({ "tool": "pen" }));
    assert!(rig.click(-1.0, 2.0).is_empty());
    assert!(rig.click(20.0, 2.0).is_empty());
    assert!(rig.click(3.0, 10.0).is_empty());
    // No target: nothing to pick into, and it stays the eyedropper.
    rig.style = None;
    assert!(rig.click(3.0, 3.0).is_empty());
    // A target that draws nothing: only the switch back.
    rig.style = Some(json!({ "tool": "crop" }));
    assert_eq!(
        rig.click(3.0, 3.0),
        [cmd("snap.tool.set", json!({ "tool": "crop" }))]
    );
    // Esc during the press picks nothing.
    rig.tool = ToolId::Eyedropper;
    rig.style = Some(json!({ "tool": "pen" }));
    rig.down(3.0, 3.0, NONE);
    rig.key(Key::Escape, NONE);
    assert!(rig.up(3.0, 3.0, NONE).is_empty());
}

#[test]
fn ctrl_is_left_to_the_ui() {
    let mut rig = Rig::new(ToolId::Number);
    let (out, handled) = rig.key(Key::Char('z'), CTRL);
    assert!(out.is_empty() && !handled);
}
