//! Text layout and raster: measurements, errors, and fingerprints for each face and alignment.

use anchan_core::Color;
use anchan_render::text::{Align, Family, TextEngine, TextStyle};
use tiny_skia::Pixmap;

use crate::support::assert_fingerprint;

fn style() -> TextStyle {
    TextStyle {
        size: 20.0,
        color: Color::new(0.1, 0.1, 0.12, 1.0).unwrap(),
        ..TextStyle::default()
    }
}

fn canvas(w: u32, h: u32) -> Pixmap {
    let mut p = Pixmap::new(w, h).unwrap();
    p.fill(tiny_skia::Color::WHITE);
    p
}

fn draw(
    engine: &mut TextEngine,
    p: &mut Pixmap,
    text: &str,
    s: &TextStyle,
    w: Option<f32>,
    x: f32,
    y: f32,
) {
    let layout = engine.layout(text, s, w).unwrap();
    engine.draw(&mut p.as_mut(), &layout, x, y);
}

fn inked(p: &Pixmap) -> usize {
    p.pixels().iter().filter(|c| c.red() < 250).count()
}

#[test]
fn single_line_faces_match_their_fingerprint() {
    let mut engine = TextEngine::new();
    let mut p = canvas(360, 170);
    let rows: [(&str, TextStyle); 5] = [
        ("Regular: Anchan 0123", style()),
        (
            "Bold: Anchan 0123",
            TextStyle {
                bold: true,
                ..style()
            },
        ),
        (
            "Italic: Anchan 0123",
            TextStyle {
                italic: true,
                ..style()
            },
        ),
        (
            "Bold italic: Anchan",
            TextStyle {
                bold: true,
                italic: true,
                ..style()
            },
        ),
        (
            "Mono: #3584E4 0123",
            TextStyle {
                family: Family::Mono,
                ..style()
            },
        ),
    ];
    for (i, (text, s)) in rows.iter().enumerate() {
        draw(
            &mut engine,
            &mut p,
            text,
            s,
            None,
            10.0,
            8.0 + 32.0 * i as f32,
        );
    }
    assert_fingerprint("text-basic", &p);
}

#[test]
fn multi_line_alignments_match_their_fingerprint() {
    let mut engine = TextEngine::new();
    let mut p = canvas(480, 96);
    let text = "Multi-line text\nwraps at the box\nwidth when a line is too long";
    for (i, align) in [Align::Left, Align::Center, Align::Right]
        .into_iter()
        .enumerate()
    {
        let s = TextStyle {
            size: 16.0,
            align,
            ..style()
        };
        draw(
            &mut engine,
            &mut p,
            text,
            &s,
            Some(140.0),
            10.0 + 160.0 * i as f32,
            8.0,
        );
    }
    assert_fingerprint("text-multiline", &p);
}

#[test]
fn layout_measures_lines_and_widths() {
    let mut engine = TextEngine::new();
    let s = style();
    let one = engine.layout("Anchan", &s, None).unwrap();
    assert_eq!(one.lines(), 1);
    assert_eq!(one.height(), 25.0, "one line at 1.25 x 20 px");
    assert!(one.width() > 40.0 && one.width() < 80.0, "{}", one.width());

    let two = engine.layout("Anchan\nAnchan", &s, None).unwrap();
    assert_eq!(
        (two.lines(), two.height(), two.width()),
        (2, 50.0, one.width())
    );

    let wrapped = engine.layout("one two three four", &s, Some(60.0)).unwrap();
    assert!(wrapped.lines() >= 3, "{}", wrapped.lines());
    assert_eq!(wrapped.width(), 60.0);

    let bold = engine
        .layout("Anchan", &TextStyle { bold: true, ..s }, None)
        .unwrap();
    assert!(bold.width() > one.width(), "bold is wider");
    let mono = engine
        .layout(
            "iiii",
            &TextStyle {
                family: Family::Mono,
                ..s
            },
            None,
        )
        .unwrap();
    let mono_m = engine
        .layout(
            "mmmm",
            &TextStyle {
                family: Family::Mono,
                ..s
            },
            None,
        )
        .unwrap();
    assert_eq!(mono.width(), mono_m.width(), "mono advances are equal");

    let empty = engine.layout("", &s, None).unwrap();
    assert_eq!(empty.width(), 0.0);
}

#[test]
fn italic_and_bold_change_the_pixels() {
    let mut engine = TextEngine::new();
    let render = |engine: &mut TextEngine, s: TextStyle| {
        let mut p = canvas(120, 40);
        draw(engine, &mut p, "Anchan", &s, None, 4.0, 4.0);
        p
    };
    let regular = render(&mut engine, style());
    let italic = render(
        &mut engine,
        TextStyle {
            italic: true,
            ..style()
        },
    );
    let bold = render(
        &mut engine,
        TextStyle {
            bold: true,
            ..style()
        },
    );
    assert_ne!(regular.data(), italic.data());
    assert!(inked(&bold) > inked(&regular), "bold has more ink");
    assert_eq!(
        regular.data(),
        render(&mut engine, style()).data(),
        "deterministic"
    );
}

#[test]
fn text_takes_its_color_and_alpha() {
    let mut engine = TextEngine::new();
    let mut p = Pixmap::new(80, 40).unwrap();
    let red = TextStyle {
        color: Color::new(1.0, 0.0, 0.0, 0.5).unwrap(),
        size: 30.0,
        ..style()
    };
    draw(&mut engine, &mut p, "MM", &red, None, 2.0, 2.0);
    let max_a = p.pixels().iter().map(|c| c.alpha()).max().unwrap();
    assert!((126..=129).contains(&max_a), "half alpha, got {max_a}");
    assert!(p.pixels().iter().all(|c| c.green() == 0 && c.blue() == 0));
}

#[test]
fn drawing_off_the_pixmap_is_clipped() {
    let mut engine = TextEngine::new();
    let mut p = canvas(20, 20);
    for (x, y) in [(-30.0, -10.0), (15.0, 15.0), (1e6, 1e6), (-1e6, 5.0)] {
        draw(&mut engine, &mut p, "Clipped text", &style(), None, x, y);
    }
}

#[test]
fn bad_sizes_and_widths_are_rejected() {
    let mut engine = TextEngine::new();
    for size in [0.0, -1.0, f32::NAN, f32::INFINITY, 5000.0] {
        let err = engine
            .layout("x", &TextStyle { size, ..style() }, None)
            .unwrap_err();
        assert_eq!(err.code, anchan_core::ErrorCode::BadParams, "size {size}");
    }
    for line_height in [0.5, f32::NAN, 9.0] {
        assert!(
            engine
                .layout(
                    "x",
                    &TextStyle {
                        line_height,
                        ..style()
                    },
                    None
                )
                .is_err()
        );
    }
    for w in [0.0, -5.0, f32::NAN] {
        assert!(engine.layout("x", &style(), Some(w)).is_err());
    }
}

#[test]
fn unknown_scripts_fall_back_without_panicking() {
    let mut engine = TextEngine::new();
    let mut p = canvas(200, 40);
    draw(
        &mut engine,
        &mut p,
        "مرحبا 你好 \u{1F600} \u{0}\t",
        &style(),
        Some(100.0),
        2.0,
        2.0,
    );
}

#[test]
fn right_to_left_lines_stay_inside_the_box() {
    let mut engine = TextEngine::new();
    let ink_span = |p: &Pixmap| {
        let xs: Vec<u32> = p
            .pixels()
            .iter()
            .enumerate()
            .filter(|(_, c)| c.alpha() > 0)
            .map(|(i, _)| i as u32 % p.width())
            .collect();
        (*xs.iter().min().unwrap(), *xs.iter().max().unwrap())
    };
    let mut spans = Vec::new();
    for align in [Align::Left, Align::Center, Align::Right] {
        let mut p = Pixmap::new(300, 40).unwrap();
        let s = TextStyle { align, ..style() };
        draw(
            &mut engine,
            &mut p,
            "\u{0645}\u{0631}\u{062d}\u{0628}\u{0627}",
            &s,
            Some(200.0),
            50.0,
            5.0,
        );
        spans.push(ink_span(&p));
    }
    let (left, center, right) = (spans[0], spans[1], spans[2]);
    assert!(
        left.0 >= 50 && left.0 < 60,
        "left starts at the box: {left:?}"
    );
    assert!(
        right.1 <= 250 && right.1 > 240,
        "right ends at the box: {right:?}"
    );
    assert!(center.0 > left.0 && center.1 < right.1, "{center:?}");
}
