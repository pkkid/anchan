//! The crop tool, driven by synthetic events: the dim and thirds while dragging, aspect
//! presets, snapping, moving and resizing, Enter applying and Esc dropping.
#![cfg(test)]

use anchan_canvas::display::{DisplayItem, Guide, GuideKind};
use anchan_canvas::tools::crop::thirds;
use anchan_canvas::{Input, Key, ToolId};
use anchan_core::{PixelRect, Rect};
use anchan_doc::CropTarget;
use serde_json::json;

use crate::support::{NONE, Rig, SHIFT, cmd, pt, rect};

fn dim(rig: &Rig) -> Option<(Rect, Rect)> {
    rig.display().items.iter().find_map(|i| match i {
        DisplayItem::CropDim { bounds, keep } => Some((*bounds, *keep)),
        _ => None,
    })
}

fn guides(rig: &Rig, kind: GuideKind) -> Vec<Guide> {
    rig.display()
        .items
        .iter()
        .filter_map(|i| match i {
            DisplayItem::Guide(g) if g.kind == kind => Some(*g),
            _ => None,
        })
        .collect()
}

fn crop_set(x: i32, y: i32, w: u32, h: u32) -> serde_json::Value {
    cmd(
        "snap.crop.set",
        json!({ "target": "shot", "rect": { "x": x, "y": y, "width": w, "height": h } }),
    )
}

#[test]
fn the_crop_dims_nothing_until_a_drag_and_shows_thirds_while_dragging() {
    let mut rig = Rig::new(ToolId::Crop);
    let image = rect(0.0, 0.0, 400.0, 300.0);
    assert_eq!(dim(&rig), Some((image, image)));
    rig.down(40.0, 30.0, NONE);
    rig.mv(160.2, 120.0, NONE);
    let keep = rect(40.0, 30.0, 120.0, 90.0);
    assert_eq!(dim(&rig), Some((image, keep)), "whole pixels");
    assert_eq!(guides(&rig, GuideKind::Thirds), thirds(keep));
    assert_eq!(
        guides(&rig, GuideKind::Thirds)[0],
        Guide {
            from: pt(80.0, 30.0),
            to: pt(80.0, 120.0),
            kind: GuideKind::Thirds
        }
    );
    // The release keeps it pending; nothing is sent until Enter.
    assert!(rig.up(160.0, 120.0, NONE).is_empty());
    assert_eq!(dim(&rig), Some((image, keep)));
    assert!(guides(&rig, GuideKind::Thirds).is_empty());
    let (out, handled) = rig.key(Key::Enter, NONE);
    assert!(handled);
    assert_eq!(out, [crop_set(40, 30, 120, 90)]);
    assert_eq!(
        rig.doc.crop().shot,
        Some(PixelRect {
            x: 40,
            y: 30,
            width: 120,
            height: 90
        })
    );
    // The applied crop is what stays kept; Enter again has nothing to apply.
    assert_eq!(dim(&rig), Some((image, keep)));
    let (out, handled) = rig.key(Key::Enter, NONE);
    assert!(out.is_empty() && !handled);
}

#[test]
fn the_crop_stays_inside_the_image_and_snaps_to_its_edges() {
    let mut rig = Rig::new(ToolId::Crop);
    rig.down(100.0, 100.0, NONE);
    rig.mv(500.0, -50.0, NONE);
    assert_eq!(dim(&rig).unwrap().1, rect(100.0, 0.0, 300.0, 100.0));
    // Within 8 px of the center line it snaps, and shows the guide.
    rig.mv(195.0, 50.0, NONE);
    assert_eq!(dim(&rig).unwrap().1, rect(100.0, 50.0, 100.0, 50.0));
    let snaps = guides(&rig, GuideKind::Snap);
    assert_eq!(
        snaps,
        [Guide {
            from: pt(200.0, 0.0),
            to: pt(200.0, 300.0),
            kind: GuideKind::Snap
        }]
    );
    rig.up(195.0, 50.0, NONE);
}

#[test]
fn window_edges_snap_too() {
    let mut rig = Rig::new(ToolId::Crop);
    rig.style =
        Some(json!({ "windows": [{ "x": 20.0, "y": 30.0, "width": 100.0, "height": 80.0 }] }));
    rig.drag((22.0, 33.0), (117.0, 105.0), NONE);
    assert_eq!(rig.key(Key::Enter, NONE).0, [crop_set(20, 30, 100, 80)]);
}

#[test]
fn an_aspect_preset_shrinks_to_the_largest_fit_and_a_move_keeps_it() {
    let mut rig = Rig::new(ToolId::Crop);
    rig.style = Some(json!({ "aspect": "16:9" }));
    rig.drag((0.0, 0.0), (171.0, 171.0), NONE);
    // 171 x 171 at 16:9 is 171 x 96.2; the engine's fit of 171 x 96 is 170 x 96.
    assert_eq!(dim(&rig).unwrap().1, rect(0.0, 0.0, 170.0, 96.0));
    // A move keeps the size.
    rig.drag((50.0, 50.0), (60.0, 60.0), NONE);
    assert_eq!(dim(&rig).unwrap().1, rect(10.0, 10.0, 170.0, 96.0));
    // The command carries the fitted rect alone, so the engine does not fit it again.
    let (out, _) = rig.key(Key::Enter, NONE);
    assert_eq!(out, [crop_set(10, 10, 170, 96)]);
}

#[test]
fn shift_makes_a_square_crop() {
    let mut rig = Rig::new(ToolId::Crop);
    rig.drag((10.0, 10.0), (60.0, 30.0), SHIFT);
    assert_eq!(dim(&rig).unwrap().1, rect(10.0, 10.0, 50.0, 50.0));
}

#[test]
fn the_crop_moves_and_resizes_from_corners_and_edges() {
    let mut rig = Rig::new(ToolId::Crop);
    rig.drag((50.0, 50.0), (150.0, 130.0), NONE);
    // Inside: move.
    rig.drag((100.0, 100.0), (130.0, 90.0), NONE);
    assert_eq!(dim(&rig).unwrap().1, rect(80.0, 40.0, 100.0, 80.0));
    // A move stops at the image edge.
    rig.drag((100.0, 100.0), (-200.0, 100.0), NONE);
    assert_eq!(dim(&rig).unwrap().1, rect(0.0, 40.0, 100.0, 80.0));
    // The bottom-right corner resizes against the top-left.
    rig.drag((100.0, 120.0), (250.0, 220.0), NONE);
    assert_eq!(dim(&rig).unwrap().1, rect(0.0, 40.0, 250.0, 180.0));
    // The right edge moves only the right side.
    rig.drag((250.0, 100.0), (300.0, 160.0), NONE);
    assert_eq!(dim(&rig).unwrap().1, rect(0.0, 40.0, 300.0, 180.0));
    // A press outside the crop starts a new one.
    rig.drag((320.0, 250.0), (390.0, 290.0), NONE);
    assert_eq!(dim(&rig).unwrap().1, rect(320.0, 250.0, 70.0, 40.0));
}

#[test]
fn esc_cancels_the_drag_then_drops_the_pending_crop() {
    let mut rig = Rig::new(ToolId::Crop);
    rig.drag((50.0, 50.0), (150.0, 130.0), NONE);
    let pending = rect(50.0, 50.0, 100.0, 80.0);
    rig.down(10.0, 10.0, NONE);
    rig.mv(30.0, 30.0, NONE);
    let (out, handled) = rig.key(Key::Escape, NONE);
    assert!(out.is_empty() && handled);
    assert_eq!(
        dim(&rig).unwrap().1,
        pending,
        "the drag is gone, the pending crop stays"
    );
    rig.up(30.0, 30.0, NONE);
    let (out, handled) = rig.key(Key::Escape, NONE);
    assert!(out.is_empty() && handled);
    assert_eq!(dim(&rig).unwrap().1, rect(0.0, 0.0, 400.0, 300.0));
    let (out, handled) = rig.key(Key::Enter, NONE);
    assert!(out.is_empty() && !handled);
}

#[test]
fn arrows_nudge_the_crop_and_a_click_changes_nothing() {
    let mut rig = Rig::new(ToolId::Crop);
    assert!(!rig.key(Key::Left, NONE).1, "nothing to nudge");
    rig.drag((50.0, 50.0), (150.0, 130.0), NONE);
    rig.key(Key::Right, NONE);
    rig.key(Key::Down, SHIFT);
    assert_eq!(dim(&rig).unwrap().1, rect(51.0, 60.0, 100.0, 80.0));
    rig.click(300.0, 280.0);
    assert_eq!(dim(&rig).unwrap().1, rect(51.0, 60.0, 100.0, 80.0));
    assert_eq!(rig.key(Key::Enter, NONE).0, [crop_set(51, 60, 100, 80)]);
}

#[test]
fn the_image_target_works_in_export_pixels_from_the_area() {
    let mut rig = Rig::new(ToolId::Crop);
    // The export lies 40 px around the screenshot.
    let area = json!({ "x": -40.0, "y": -40.0, "width": 480.0, "height": 380.0 });
    rig.style = Some(json!({ "target": "image", "area": area }));
    let bounds = rect(-40.0, -40.0, 480.0, 380.0);
    assert_eq!(dim(&rig), Some((bounds, bounds)));
    rig.drag((-20.0, -20.0), (100.0, 100.0), NONE);
    assert_eq!(
        rig.key(Key::Enter, NONE).0,
        [cmd(
            "snap.crop.set",
            json!({ "target": "image", "rect": { "x": 20, "y": 20, "width": 120, "height": 120 } })
        )]
    );
    assert_eq!(
        rig.doc.crop().get(CropTarget::Image),
        Some(PixelRect {
            x: 20,
            y: 20,
            width: 120,
            height: 120
        })
    );
    // The applied crop shows back in canvas coordinates.
    assert_eq!(dim(&rig).unwrap().1, rect(-20.0, -20.0, 120.0, 120.0));
    // Without an area the image target does nothing.
    rig.style = Some(json!({ "target": "image" }));
    assert_eq!(dim(&rig), None);
    assert!(rig.drag((0.0, 0.0), (50.0, 50.0), NONE).is_empty());
}

#[test]
fn an_existing_crop_is_kept_and_can_be_resized() {
    let mut rig = Rig::new(ToolId::Crop);
    rig.drag((0.0, 0.0), (200.0, 100.0), NONE);
    rig.key(Key::Enter, NONE);
    // A rebuilt tool (after a switch) starts from the document's crop.
    rig.tool = ToolId::Select;
    rig.key(Key::Char('c'), NONE);
    assert_eq!(rig.tool, ToolId::Crop);
    rig.run(Input::PointerLeave);
    assert_eq!(dim(&rig).unwrap().1, rect(0.0, 0.0, 200.0, 100.0));
    rig.drag((100.0, 100.0), (100.0, 150.0), NONE);
    assert_eq!(rig.key(Key::Enter, NONE).0, [crop_set(0, 0, 200, 150)]);
}

#[test]
fn a_move_never_snaps_out_of_the_image() {
    let mut rig = Rig::new(ToolId::Crop);
    // A window edge just past the image's right edge.
    rig.style =
        Some(json!({ "windows": [{ "x": 300.0, "y": 0.0, "width": 103.0, "height": 50.0 }] }));
    rig.drag((250.0, 100.0), (398.0, 200.0), NONE);
    assert_eq!(
        dim(&rig).unwrap().1,
        rect(250.0, 100.0, 150.0, 100.0),
        "snapped to 400"
    );
    rig.drag((300.0, 150.0), (301.0, 150.0), NONE);
    rig.drag((300.0, 150.0), (303.0, 150.0), NONE);
    assert_eq!(dim(&rig).unwrap().1.right(), 400.0);
    assert_eq!(rig.key(Key::Enter, NONE).0, [crop_set(250, 100, 150, 100)]);
}

#[test]
fn an_image_crop_larger_than_the_export_is_cut_to_it_and_moves() {
    let mut rig = Rig::new(ToolId::Crop);
    rig.doc
        .apply(anchan_doc::Op::Crop {
            target: CropTarget::Image,
            rect: Some(PixelRect {
                x: 0,
                y: 0,
                width: 900,
                height: 900,
            }),
        })
        .unwrap();
    let area = json!({ "x": 0.0, "y": 0.0, "width": 400.0, "height": 300.0 });
    rig.style = Some(json!({ "target": "image", "area": area }));
    assert_eq!(dim(&rig).unwrap().1, rect(0.0, 0.0, 400.0, 300.0));
    rig.drag((200.0, 150.0), (260.0, 150.0), NONE);
    assert_eq!(dim(&rig).unwrap().1, rect(0.0, 0.0, 400.0, 300.0));
}

#[test]
fn an_aspect_crop_shows_exactly_what_applies() {
    let mut rig = Rig::new(ToolId::Crop);
    rig.style = Some(json!({ "aspect": "16:9" }));
    rig.drag((0.0, 0.0), (101.0, 57.0), NONE);
    // 101 x 57 at 16:9 is the engine's 101 x 56.
    let keep = dim(&rig).unwrap().1;
    assert_eq!(keep, rect(0.0, 0.0, 101.0, 56.0));
    assert_eq!(rig.key(Key::Enter, NONE).0, [crop_set(0, 0, 101, 56)]);
}

#[test]
fn image_crops_round_on_the_export_grid() {
    let mut rig = Rig::new(ToolId::Crop);
    let area = json!({ "x": 0.5, "y": 0.5, "width": 100.0, "height": 100.0 });
    rig.style = Some(json!({ "target": "image", "area": area }));
    rig.drag((0.5, 0.5), (100.5, 100.5), NONE);
    assert_eq!(dim(&rig).unwrap().1, rect(0.5, 0.5, 100.0, 100.0));
    assert_eq!(
        rig.key(Key::Enter, NONE).0,
        [cmd(
            "snap.crop.set",
            json!({ "target": "image", "rect": { "x": 0, "y": 0, "width": 100, "height": 100 } })
        )]
    );
}
