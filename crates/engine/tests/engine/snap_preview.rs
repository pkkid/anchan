//! How long one drag-move frame takes on a full-size capture (M3.22): the edit, then the
//! preview the stage shows. Prints the numbers (`cargo test -p shade-engine --release
//! snap_perf -- --nocapture`); a release build also checks the 16 ms budget.
#![cfg(test)]

use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};
use shade_engine::Session;
use shade_platform::{Fixture, Platform, RgbaImage};

/// A 2560 x 1440 screen with some texture, so nothing compresses away.
fn screen() -> RgbaImage {
    let (w, h) = (2560u32, 1440u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            px.extend_from_slice(&[(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 256) as u8, 255]);
        }
    }
    RgbaImage::new(w, h, px).unwrap()
}

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.execute(id, params)
        .unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A captured 2560 x 1440 screen with a frame and several annotations; the id of a rect.
fn busy_session() -> (Session, u64) {
    let fixture = Fixture::with_screen(screen());
    let mut s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fixture));
    run(&mut s, "snap.capture", json!({ "mode": "screen" }));
    run(
        &mut s,
        "snap.frame.background.set",
        json!({ "kind": "solid", "color": {"r": 0.2, "g": 0.5, "b": 0.9, "a": 1.0} }),
    );
    run(&mut s, "snap.frame.padding.set", json!({ "percent": 6 }));
    run(&mut s, "snap.frame.radius.set", json!({ "px": 12 }));
    run(&mut s, "snap.frame.shadow.set", json!({ "size": 30 }));
    let rect = run(
        &mut s,
        "snap.annot.add",
        json!({"kind": "rect", "geometry": {"rect": {"x": 200, "y": 200, "width": 600, "height": 300}}}),
    )["id"]
        .as_u64()
        .unwrap();
    let pen: Vec<Value> = (0..200)
        .map(|i| json!({"x": 300.0 + f64::from(i) * 5.0, "y": 900.0 + (f64::from(i) / 10.0).sin() * 80.0}))
        .collect();
    for params in [
        json!({"kind": "arrow", "geometry": {"start": {"x": 1200, "y": 300}, "end": {"x": 1800, "y": 700}}}),
        json!({"kind": "oval", "geometry": {"rect": {"x": 1500, "y": 900, "width": 400, "height": 250}}}),
        json!({"kind": "pen", "geometry": {"points": pen}}),
        json!({"kind": "text", "geometry": {"origin": {"x": 400, "y": 600}}, "text": "Look here"}),
        json!({"kind": "number", "geometry": {"center": {"x": 2100, "y": 300}}}),
        json!({"kind": "hide", "geometry": {"rect": {"x": 2000, "y": 1000, "width": 300, "height": 200}}}),
    ] {
        run(&mut s, "snap.annot.add", params);
    }
    (s, rect)
}

/// The median of `n` runs of `f`.
fn median(n: usize, mut f: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..n)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .collect();
    times.sort();
    times[n / 2]
}

/// One move of the rect, coalesced as a drag is.
fn edit(s: &mut Session, id: u64) {
    run(
        s,
        "snap.annot.move",
        json!({"ids": [id], "dx": 1, "dy": 1, "coalesce": "perf"}),
    );
}

#[test]
fn a_drag_move_frame_on_a_full_size_capture() {
    let (mut s, id) = busy_session();
    // A dev build only checks the frame works; its times mean nothing, so it runs one.
    let n = if cfg!(debug_assertions) { 1 } else { 15 };

    // The old preview path, for comparison: a PNG in base64 through JSON, decoded again by
    // the stage. Only a release build times it (`png_render` covers the path itself).
    if !cfg!(debug_assertions) {
        let png = median(n, || {
            edit(&mut s, id);
            let out = run(&mut s, "snap.render", json!({ "scale": 1.0 }));
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(out["png"].as_str().unwrap())
                .unwrap();
            let image = RgbaImage::from_png(&bytes).unwrap();
            assert_eq!(image.width(), out["width"].as_u64().unwrap() as u32);
        });
        println!("M3.22 drag-move frame, 2560x1440, png path: {png:?}");
    }

    // The stage's path: pixels kept on the session, only the changed box copied out.
    run(
        &mut s,
        "snap.render",
        json!({ "scale": 1.0, "preview": true }),
    );
    let fast = median(n, || {
        edit(&mut s, id);
        let out = run(
            &mut s,
            "snap.render",
            json!({ "scale": 1.0, "preview": true }),
        );
        let p = s.snap_preview().unwrap();
        let c = &out["changed"];
        assert!(c["width"].as_u64().unwrap() > 0, "the move changed pixels");
        let (x, y) = (
            c["x"].as_u64().unwrap() as usize,
            c["y"].as_u64().unwrap() as usize,
        );
        let (w, h) = (
            c["width"].as_u64().unwrap() as usize,
            c["height"].as_u64().unwrap() as usize,
        );
        let stride = p.width() as usize * 4;
        let mut region = Vec::with_capacity(w * h * 4);
        for row in p.pixels().chunks_exact(stride).skip(y).take(h) {
            region.extend_from_slice(&row[x * 4..(x + w) * 4]);
        }
        assert_eq!(region.len(), w * h * 4);
    });
    let profile = if cfg!(debug_assertions) {
        "dev"
    } else {
        "release"
    };
    println!("M3.22 drag-move frame, 2560x1440, preview path ({profile}): {fast:?}");
    if !cfg!(debug_assertions) {
        assert!(
            fast < Duration::from_millis(16),
            "{fast:?} is over a 60 Hz frame"
        );
    }
}

/// `snap.render` at `scale`, decoded.
fn png_render(s: &mut Session, scale: f64) -> RgbaImage {
    let out = run(s, "snap.render", json!({ "scale": scale }));
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(out["png"].as_str().unwrap())
        .unwrap();
    RgbaImage::from_png(&bytes).unwrap()
}

/// The preview at `scale` is `snap.render` at `scale`, premultiplied, and `changed` covers
/// every pixel that differs from the preview before it.
fn same_as_render(s: &mut Session, scale: f64, before: &mut Option<Vec<u8>>, what: &str) {
    let out = run(s, "snap.render", json!({ "scale": scale, "preview": true }));
    let p = s.snap_preview().unwrap();
    let (w, pixels) = (p.width() as usize, p.pixels().to_vec());
    let image = png_render(s, scale);
    // `snap.render` gives straight alpha; the preview is premultiplied, as the GPU takes it.
    let straight: Vec<u8> = image
        .pixels()
        .chunks(4)
        .flat_map(|px| {
            let m = |c: u8| ((u16::from(c) * u16::from(px[3]) + 127) / 255) as u8;
            [m(px[0]), m(px[1]), m(px[2]), px[3]]
        })
        .collect();
    assert_eq!(
        (image.width(), image.height()),
        (
            out["width"].as_u64().unwrap() as u32,
            out["height"].as_u64().unwrap() as u32
        ),
        "{what}"
    );
    if let Some(i) = straight.iter().zip(&pixels).position(|(a, b)| a != b) {
        panic!(
            "{what} at {scale}: byte {i} of {} differs: {:?} vs {:?}",
            pixels.len(),
            &straight[i / 4 * 4..i / 4 * 4 + 4],
            &pixels[i / 4 * 4..i / 4 * 4 + 4]
        );
    }
    if let (Some(old), Some(c)) = (before.as_ref(), out["changed"].as_object())
        && old.len() == pixels.len()
    {
        let (x0, y0) = (
            c["x"].as_u64().unwrap() as usize,
            c["y"].as_u64().unwrap() as usize,
        );
        let (cw, ch) = (
            c["width"].as_u64().unwrap() as usize,
            c["height"].as_u64().unwrap() as usize,
        );
        for (i, (a, b)) in old.chunks(4).zip(pixels.chunks(4)).enumerate() {
            let (x, y) = (i % w, i / w);
            let inside = (x0..x0 + cw).contains(&x) && (y0..y0 + ch).contains(&y);
            assert!(a == b || inside, "{what}: ({x}, {y}) changed outside {c:?}");
        }
    }
    *before = Some(pixels);
}

#[test]
fn the_preview_gives_the_pixels_of_snap_render_through_every_kind_of_edit() {
    let fixture = Fixture::with_screen({
        let mut px = Vec::new();
        for y in 0..90u32 {
            for x in 0..160u32 {
                px.extend_from_slice(&[(x * 3) as u8, (y * 5) as u8, ((x * y) % 256) as u8, 255]);
            }
        }
        RgbaImage::new(160, 90, px).unwrap()
    });
    let mut s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fixture));
    run(&mut s, "snap.capture", json!({ "mode": "screen" }));
    for scale in [1.0, 0.5, 1.75] {
        let mut before = None;
        same_as_render(&mut s, scale, &mut before, "plain");
        let rect = run(
            &mut s,
            "snap.annot.add",
            json!({"kind": "rect", "geometry": {"rect": {"x": 10, "y": 10, "width": 40, "height": 20}}}),
        )["id"]
            .clone();
        same_as_render(&mut s, scale, &mut before, "a rect");
        run(
            &mut s,
            "snap.annot.move",
            json!({"ids": [rect], "dx": 7, "dy": 3}),
        );
        same_as_render(&mut s, scale, &mut before, "a moved rect");
        let blur = run(
            &mut s,
            "snap.annot.add",
            json!({"kind": "hide", "geometry": {"rect": {"x": 60, "y": 30, "width": 30, "height": 30}}, "style": {"mode": "blur"}}),
        )["id"]
            .clone();
        same_as_render(&mut s, scale, &mut before, "a blur");
        // A redact paints over the source, which the blur samples: the base is drawn again.
        let redact = run(
            &mut s,
            "snap.annot.add",
            json!({"kind": "hide", "geometry": {"rect": {"x": 70, "y": 35, "width": 10, "height": 10}}, "style": {"mode": "redact"}}),
        )["id"]
            .clone();
        same_as_render(&mut s, scale, &mut before, "a redact under the blur");
        run(
            &mut s,
            "snap.annot.move",
            json!({"ids": [redact], "dx": 4, "dy": 0}),
        );
        same_as_render(&mut s, scale, &mut before, "a moved redact");
        run(&mut s, "snap.annot.delete", json!({"ids": [blur, redact]}));
        same_as_render(&mut s, scale, &mut before, "hides deleted");
        run(
            &mut s,
            "snap.frame.background.set",
            json!({ "kind": "solid", "color": {"r": 0.9, "g": 0.4, "b": 0.1, "a": 1.0} }),
        );
        run(&mut s, "snap.frame.padding.set", json!({ "percent": 10 }));
        run(&mut s, "snap.frame.shadow.set", json!({ "size": 20 }));
        same_as_render(&mut s, scale, &mut before, "a frame");
        run(
            &mut s,
            "snap.crop.set",
            json!({"target": "shot", "rect": {"x": 5, "y": 5, "width": 120, "height": 70}}),
        );
        same_as_render(&mut s, scale, &mut before, "a crop");
        run(&mut s, "snap.rotate", json!({"quarter_turns": 1}));
        same_as_render(&mut s, scale, &mut before, "a rotation");
        for _ in 0..4 {
            run(&mut s, "snap.undo", json!({}));
            same_as_render(&mut s, scale, &mut before, "undo");
        }
        run(&mut s, "snap.annot.clear", json!({}));
        same_as_render(&mut s, scale, &mut before, "cleared");
        while s.execute("snap.undo", json!({})).is_ok() {}
        run(&mut s, "snap.capture", json!({ "mode": "screen" }));
    }
    // Not with a path, and disabled with no document.
    assert!(
        s.execute(
            "snap.render",
            json!({"preview": true, "path": "/nonexistent/x.png"})
        )
        .is_err()
    );
    run(&mut s, "snap.new", json!({}));
    assert!(
        s.snap_preview().is_none(),
        "closing the image drops the preview"
    );
    assert!(s.execute("snap.render", json!({"preview": true})).is_err());
}

/// `pixels` (straight alpha) premultiplied, as the preview keeps them.
fn premultiplied(image: &RgbaImage) -> Vec<u8> {
    image
        .pixels()
        .chunks(4)
        .flat_map(|px| {
            let m = |c: u8| ((u16::from(c) * u16::from(px[3]) + 127) / 255) as u8;
            [m(px[0]), m(px[1]), m(px[2]), px[3]]
        })
        .collect()
}

#[test]
fn a_draft_previews_exactly_the_annotation_it_becomes() {
    let fixture = Fixture::with_screen({
        let mut px = Vec::new();
        for y in 0..90u32 {
            for x in 0..160u32 {
                px.extend_from_slice(&[(x * 3) as u8, (y * 5) as u8, ((x * y) % 256) as u8, 255]);
            }
        }
        RgbaImage::new(160, 90, px).unwrap()
    });
    let mut s = Session::new()
        .unwrap()
        .with_platform(Platform::fixture(&fixture));
    run(&mut s, "snap.capture", json!({ "mode": "screen" }));
    run(&mut s, "snap.frame.padding.set", json!({ "percent": 8 }));
    // Something under the drafts, for the hides to blur and the highlighter to tint.
    run(
        &mut s,
        "snap.annot.add",
        json!({"kind": "rect", "geometry": {"rect": {"x": 20, "y": 20, "width": 60, "height": 40}}, "style": {"fill": "#33cc33"}}),
    );
    run(
        &mut s,
        "snap.annot.add",
        json!({"kind": "number", "geometry": {"center": {"x": 120, "y": 20}}}),
    );
    let pen: Vec<Value> = (0..30)
        .map(|i| json!({"x": 10.0 + f64::from(i) * 4.0, "y": 60.0 + (f64::from(i) / 3.0).sin() * 15.0}))
        .collect();
    let drafts = [
        json!({"kind": "arrow", "geometry": {"start": {"x": 10, "y": 80}, "end": {"x": 140, "y": 15}}, "style": {"width": 6}}),
        json!({"kind": "arrow", "geometry": {"start": {"x": 10, "y": 10}, "end": {"x": 140, "y": 70}, "control": {"x": 30, "y": 70}}, "style": {"path": "curved", "heads": "both"}}),
        json!({"kind": "line", "geometry": {"start": {"x": 15, "y": 15}, "end": {"x": 130, "y": 75}}, "style": {"width": 12}}),
        json!({"kind": "pen", "geometry": {"points": pen.clone()}}),
        json!({"kind": "highlighter", "geometry": {"points": pen}}),
        json!({"kind": "oval", "geometry": {"rect": {"x": 40, "y": 10, "width": 70, "height": 50}}}),
        json!({"kind": "hide", "geometry": {"rect": {"x": 30, "y": 25, "width": 50, "height": 30}}, "style": {"mode": "blur"}}),
        json!({"kind": "hide", "geometry": {"rect": {"x": 30, "y": 25, "width": 50, "height": 30}}, "style": {"mode": "pixelate", "shape": "ellipse"}}),
        json!({"kind": "hide", "geometry": {"rect": {"x": 30, "y": 25, "width": 50, "height": 30}}, "style": {"mode": "redact"}}),
        json!({"kind": "number", "geometry": {"center": {"x": 80, "y": 45}}}),
        json!({"kind": "text", "geometry": {"origin": {"x": 20, "y": 30}}, "text": "Draft"}),
    ];
    for scale in [1.0, 0.5, 1.75] {
        let plain = run(
            &mut s,
            "snap.render",
            json!({ "scale": scale, "preview": true }),
        );
        let plain_pixels = s.snap_preview().unwrap().pixels().to_vec();
        for params in &drafts {
            let what = format!("{} at {scale}", params["kind"]);
            let state = run(&mut s, "snap.annot.add", params.clone());
            let shape = state["annotations"].as_array().unwrap().last().unwrap()["shape"].clone();
            let added = png_render(&mut s, scale);
            run(&mut s, "snap.undo", json!({}));
            let before = run(&mut s, "snap.inspect", json!({}));

            // A plain render with the draft is the render with the annotation added.
            let out = run(
                &mut s,
                "snap.render",
                json!({ "scale": scale, "draft": shape }),
            );
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(out["png"].as_str().unwrap())
                .unwrap();
            assert!(
                RgbaImage::from_png(&bytes).unwrap().pixels() == added.pixels(),
                "{what}: render"
            );

            // So is the preview, premultiplied, and `changed` covers the draft.
            let out = run(
                &mut s,
                "snap.render",
                json!({ "scale": scale, "preview": true, "draft": shape }),
            );
            let p = s.snap_preview().unwrap();
            assert!(
                p.pixels() == premultiplied(&added).as_slice(),
                "{what}: preview"
            );
            assert!(
                out["changed"]["width"].as_u64().unwrap() > 0,
                "{what}: changed"
            );

            // Neither touched the document or its history; without the draft it is gone.
            assert_eq!(run(&mut s, "snap.inspect", json!({})), before, "{what}");
            let out = run(
                &mut s,
                "snap.render",
                json!({ "scale": scale, "preview": true }),
            );
            assert_eq!(out["width"], plain["width"]);
            assert!(
                s.snap_preview().unwrap().pixels() == plain_pixels.as_slice(),
                "{what}: gone"
            );
        }
    }
    // A draft is checked as an annotation is.
    assert!(
        s.execute(
            "snap.render",
            json!({"preview": true, "draft": {"kind": "rect", "rect": {"x": 1}}})
        )
        .is_err()
    );
}
