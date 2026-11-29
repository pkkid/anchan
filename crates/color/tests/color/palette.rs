//! Palette file formats: golden output, round trips, hand-built inputs, errors and fuzzing.

use proptest::prelude::*;
use serde_json::json;
use shade_color::palette::{self, MAX_BYTES, MAX_COLORS, MAX_NAME_CHARS};
use shade_color::{Palette, PaletteEntry, PaletteError, PaletteFormat};
use shade_core::Color;
use shade_core::testing::proptest_cases;

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::from_rgba8(r, g, b, a)
}

fn sample() -> Palette {
    Palette::new(
        "Brand",
        vec![
            PaletteEntry::new("Blue", rgba(53, 132, 228, 255)),
            PaletteEntry::new("Green", rgba(46, 194, 126, 255)),
            PaletteEntry::new("", rgba(0, 0, 0, 255)),
            PaletteEntry::new("Light Gray", rgba(255, 255, 255, 255)),
        ],
    )
}

/// Writes, failing the test on an error. A macro so the unwrap sits inside the test.
macro_rules! out {
    ($format:expr, $p:expr $(,)?) => {
        palette::write($format, $p).unwrap()
    };
}

/// Reads, failing the test on an error.
macro_rules! back {
    ($format:expr, $bytes:expr $(,)?) => {
        palette::read($format, $bytes).unwrap()
    };
}

/// The colors at 8 bits, which is what every interchange format keeps.
fn bytes8(p: &Palette) -> Vec<[u8; 4]> {
    p.colors.iter().map(|e| e.color.to_rgba8()).collect()
}

fn names(p: &Palette) -> Vec<&str> {
    p.colors.iter().map(|e| e.name.as_str()).collect()
}

// Registry --------------------------------------------------------------------------------

#[test]
fn format_ids_are_stable_and_round_trip() {
    let ids: Vec<_> = PaletteFormat::ALL.iter().map(|f| f.id()).collect();
    assert_eq!(ids, ["gpl", "ase", "json", "css", "scss", "hex"]);
    for f in PaletteFormat::ALL {
        assert_eq!(PaletteFormat::from_id(f.id()), Some(f));
        assert_eq!(serde_json::to_value(f).unwrap(), json!(f.id()));
        assert_eq!(PaletteFormat::from_extension(f.extension()), Some(f));
        assert!(!f.label().is_empty());
    }
    assert_eq!(PaletteFormat::from_id("GPL"), None);
    assert_eq!(
        PaletteFormat::from_extension("GPL"),
        Some(PaletteFormat::Gpl)
    );
    assert_eq!(
        PaletteFormat::from_extension("hex"),
        Some(PaletteFormat::Hex)
    );
    assert_eq!(PaletteFormat::from_extension("png"), None);
    let readable: Vec<_> = PaletteFormat::ALL
        .into_iter()
        .filter(|f| f.can_read())
        .collect();
    assert_eq!(
        readable,
        [
            PaletteFormat::Gpl,
            PaletteFormat::Ase,
            PaletteFormat::Json,
            PaletteFormat::Hex
        ]
    );
}

#[test]
fn sniff_finds_each_readable_format() {
    let p = sample();
    for f in [
        PaletteFormat::Gpl,
        PaletteFormat::Ase,
        PaletteFormat::Json,
        PaletteFormat::Hex,
    ] {
        assert_eq!(PaletteFormat::sniff(&out!(f, &p)), f, "{f:?}");
    }
    assert_eq!(
        PaletteFormat::sniff(b"\xEF\xBB\xBF  \nGIMP Palette\n"),
        PaletteFormat::Gpl
    );
    assert_eq!(PaletteFormat::sniff(b""), PaletteFormat::Hex);
}

#[test]
fn css_and_scss_are_write_only() {
    for f in [PaletteFormat::Css, PaletteFormat::Scss] {
        assert_eq!(palette::read(f, b"x"), Err(PaletteError::WriteOnly(f)));
    }
    let err: shade_core::Error = PaletteError::WriteOnly(PaletteFormat::Css).into();
    assert_eq!(err.code, shade_core::ErrorCode::BadParams);
}

// GIMP .gpl -------------------------------------------------------------------------------

const SAMPLE_GPL: &str = "GIMP Palette\nName: Brand\nColumns: 0\n#\n 53 132 228\tBlue\n 46 194 126\tGreen\n  0   0   0\n255 255 255\tLight Gray\n";

#[test]
fn gpl_output_is_byte_stable() {
    let p = sample();
    let once = out!(PaletteFormat::Gpl, &p);
    assert_eq!(String::from_utf8(once.clone()).unwrap(), SAMPLE_GPL);
    assert_eq!(out!(PaletteFormat::Gpl, &p), once);
    // Writing what was read gives the same bytes again.
    assert_eq!(
        out!(PaletteFormat::Gpl, &back!(PaletteFormat::Gpl, &once)),
        once
    );
}

#[test]
fn gpl_round_trips() {
    let p = sample();
    let back = back!(PaletteFormat::Gpl, &out!(PaletteFormat::Gpl, &p));
    assert_eq!(back, p);
}

#[test]
fn gpl_writer_drops_alpha_and_flattens_names() {
    let p = Palette::new(
        "Two\nlines",
        vec![PaletteEntry::new("a\tb\r\n", rgba(1, 2, 3, 128))],
    );
    let text = String::from_utf8(out!(PaletteFormat::Gpl, &p)).unwrap();
    assert_eq!(
        text,
        "GIMP Palette\nName: Two lines\nColumns: 0\n#\n  1   2   3\ta b\n"
    );
}

#[test]
fn gpl_reader_is_lenient_about_layout() {
    let input =
        b"\xEF\xBB\xBFGIMP Palette\r\nName:  Old Web \r\nColumns: 16\r\n# a comment\r\n\r\n\
                  255\t0 0  Red  Thing\r\n0 255 0\r\nVersion: 2\r\n  0 0 255 Caf\xE9\r\n";
    let p = back!(PaletteFormat::Gpl, input);
    assert_eq!(p.name, "Old Web");
    assert_eq!(
        bytes8(&p),
        [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]
    );
    assert_eq!(names(&p), ["Red  Thing", "", "Caf\u{FFFD}"]);
}

#[test]
fn gpl_reads_rgba_channels() {
    let p = back!(
        PaletteFormat::Gpl,
        b"GIMP Palette\nChannels: RGBA\n10 20 30 40 Glass\n",
    );
    assert_eq!(bytes8(&p), [[10, 20, 30, 40]]);
    assert_eq!(names(&p), ["Glass"]);
}

#[test]
fn gpl_errors_name_the_line() {
    let e = palette::read(PaletteFormat::Gpl, b"Name: x\n").unwrap_err();
    assert!(
        matches!(e, PaletteError::Invalid { ref at, .. } if at == "line 1"),
        "{e}"
    );
    let e = palette::read(PaletteFormat::Gpl, b"GIMP Palette\n1 2 3\n1 2 256 Bad\n").unwrap_err();
    assert!(
        matches!(e, PaletteError::Invalid { ref at, .. } if at == "line 3"),
        "{e}"
    );
    assert!(e.to_string().contains("\"256\""), "{e}");
    let e = palette::read(PaletteFormat::Gpl, b"GIMP Palette\n1 2\n").unwrap_err();
    assert!(e.to_string().contains("expected 3 numbers, found 2"), "{e}");
}

// Adobe .ase ------------------------------------------------------------------------------

/// Builds an `.ase` by hand, independently of the writer.
struct Ase(Vec<u8>, u32);

impl Ase {
    fn new() -> Self {
        Ase(Vec::new(), 0)
    }
    fn name(s: &str) -> Vec<u8> {
        let mut units: Vec<u16> = s.encode_utf16().collect();
        units.push(0);
        let mut out = (units.len() as u16).to_be_bytes().to_vec();
        for u in units {
            out.extend(u.to_be_bytes());
        }
        out
    }
    fn block(mut self, kind: u16, body: Vec<u8>) -> Self {
        self.0.extend(kind.to_be_bytes());
        self.0.extend((body.len() as u32).to_be_bytes());
        self.0.extend(body);
        self.1 += 1;
        self
    }
    fn group(self, name: &str) -> Self {
        self.block(0xC001, Ase::name(name))
    }
    fn end(self) -> Self {
        self.block(0xC002, Vec::new())
    }
    fn color(self, name: &str, model: &[u8; 4], values: &[f32]) -> Self {
        let mut body = Ase::name(name);
        body.extend(model);
        for v in values {
            body.extend(v.to_be_bytes());
        }
        body.extend(2u16.to_be_bytes());
        self.block(0x0001, body)
    }
    fn bytes(&self) -> Vec<u8> {
        let mut out = b"ASEF\x00\x01\x00\x00".to_vec();
        out.extend(self.1.to_be_bytes());
        out.extend(&self.0);
        out
    }
}

#[test]
fn ase_round_trips() {
    let p = sample();
    let back = back!(PaletteFormat::Ase, &out!(PaletteFormat::Ase, &p));
    assert_eq!(back.name, "Brand");
    assert_eq!(names(&back), names(&p));
    assert_eq!(bytes8(&back), bytes8(&p));
    for (a, b) in back.colors.iter().zip(&p.colors) {
        assert!((a.color.r() - b.color.r()).abs() < 1e-6);
    }
}

#[test]
fn ase_output_matches_the_layout() {
    let p = Palette::new("G", vec![PaletteEntry::new("A", rgba(255, 0, 0, 255))]);
    let want = Ase::new()
        .group("G")
        .color("A", b"RGB ", &[1.0, 0.0, 0.0])
        .end()
        .bytes();
    assert_eq!(out!(PaletteFormat::Ase, &p), want);
    // No palette name, no group.
    let p = Palette::new("", vec![PaletteEntry::new("A", rgba(255, 0, 0, 128))]);
    let want = Ase::new().color("A", b"RGB ", &[1.0, 0.0, 0.0]).bytes();
    assert_eq!(out!(PaletteFormat::Ase, &p), want);
}

#[test]
fn ase_reads_every_color_model() {
    let file = Ase::new()
        .group("One")
        .color("rgb", b"RGB ", &[0.0, 0.5, 1.0])
        .color("cmyk", b"CMYK", &[1.0, 0.0, 0.0, 0.0])
        .end()
        .group("Two")
        .color("white lab", b"LAB ", &[1.0, 0.0, 0.0])
        .color("red lab 100", b"LAB ", &[54.29, 80.80, 69.89])
        .color("gray", b"Gray", &[0.5])
        .color("black gray", b"Gray", &[0.0])
        .end()
        .bytes();
    let p = back!(PaletteFormat::Ase, &file);
    // Two groups: no single name to take.
    assert_eq!(p.name, "");
    assert_eq!(
        names(&p),
        [
            "rgb",
            "cmyk",
            "white lab",
            "red lab 100",
            "gray",
            "black gray"
        ]
    );
    assert_eq!(
        bytes8(&p),
        [
            [0, 128, 255, 255],
            [0, 255, 255, 255],
            [255, 255, 255, 255],
            [255, 0, 0, 255],
            [128, 128, 128, 255],
            [0, 0, 0, 255],
        ]
    );
}

#[test]
fn ase_skips_unknown_blocks_and_fails_on_missing_ones() {
    let mut file = Ase::new()
        .block(0x0042, vec![1, 2, 3])
        .color("x", b"RGB ", &[1.0, 1.0, 1.0])
        .bytes();
    let p = back!(PaletteFormat::Ase, &file);
    assert_eq!(bytes8(&p), [[255, 255, 255, 255]]);
    // A file cut between blocks is not a shorter palette.
    file[8..12].copy_from_slice(&3u32.to_be_bytes());
    let e = palette::read(PaletteFormat::Ase, &file).unwrap_err();
    assert!(e.to_string().contains("ends early"), "{e}");
}

#[test]
fn ase_errors_are_clear() {
    let err = |bytes: &[u8]| {
        palette::read(PaletteFormat::Ase, bytes)
            .unwrap_err()
            .to_string()
    };
    assert!(err(b"ASEX\0\x01\0\0\0\0\0\0").contains("signature"));
    assert!(err(b"ASEF\0\x02\0\0\0\0\0\0").contains("version 2"));
    assert!(err(b"ASEF\0\x01").contains("ends early"));
    let bad_model = Ase::new().color("x", b"HSB ", &[1.0, 1.0, 1.0]).bytes();
    assert!(err(&bad_model).contains("\"HSB \""));
    let nan = Ase::new()
        .color("x", b"RGB ", &[f32::NAN, 0.0, 0.0])
        .bytes();
    assert!(err(&nan).contains("finite"));
    // A name longer than its block is caught inside the block, not read from the next one.
    let mut short = Ase::new().color("abc", b"RGB ", &[1.0, 1.0, 1.0]).bytes();
    short[14..18].copy_from_slice(&4u32.to_be_bytes());
    assert!(err(&short).contains("ends early"), "{}", err(&short));
    // A hostile name length.
    let mut long = Ase::new().color("abc", b"RGB ", &[1.0, 1.0, 1.0]).bytes();
    long[18..20].copy_from_slice(&u16::MAX.to_be_bytes());
    assert!(err(&long).contains("name is over"), "{}", err(&long));
}

#[test]
fn ase_names_are_cut_without_splitting_a_pair() {
    let name = "\u{1F3A8}".repeat(2 * MAX_NAME_CHARS + 3);
    let p = Palette::new("", vec![PaletteEntry::new(name, Color::BLACK)]);
    let back = back!(PaletteFormat::Ase, &out!(PaletteFormat::Ase, &p));
    assert_eq!(back.colors[0].name, "\u{1F3A8}".repeat(MAX_NAME_CHARS));
}

// Shade JSON ------------------------------------------------------------------------------

#[test]
fn json_round_trips_losslessly() {
    let mut p = sample();
    p.colors.push(PaletteEntry::new(
        "Third",
        Color::new(1.0 / 3.0, 0.1, 0.7, 0.25).unwrap(),
    ));
    let bytes = out!(PaletteFormat::Json, &p);
    assert_eq!(back!(PaletteFormat::Json, &bytes), p);
    assert_eq!(
        out!(PaletteFormat::Json, &back!(PaletteFormat::Json, &bytes)),
        bytes
    );
}

#[test]
fn json_layout_is_fixed() {
    let p = Palette::new("B", vec![PaletteEntry::new("W", Color::WHITE)]);
    let text = String::from_utf8(out!(PaletteFormat::Json, &p)).unwrap();
    assert_eq!(
        text,
        r#"{
  "version": 1,
  "name": "B",
  "colors": [
    {
      "name": "W",
      "color": {
        "r": 1.0,
        "g": 1.0,
        "b": 1.0,
        "a": 1.0
      }
    }
  ]
}
"#
    );
}

#[test]
fn json_keeps_unknown_fields() {
    let input = json!({
        "version": 1,
        "name": "Kept",
        "zeta": [1, 2],
        "author": {"who": "someone"},
        "colors": [
            {"name": "A", "color": {"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0}, "tags": ["x"]}
        ]
    });
    let p = back!(PaletteFormat::Json, input.to_string().as_bytes());
    assert_eq!(p.extra.get("author"), Some(&json!({"who": "someone"})));
    assert_eq!(p.colors[0].extra.get("tags"), Some(&json!(["x"])));
    let out: serde_json::Value = serde_json::from_slice(&out!(PaletteFormat::Json, &p)).unwrap();
    assert_eq!(out, input);
}

#[test]
fn json_defaults_and_versions() {
    let p = back!(PaletteFormat::Json, b"{}");
    assert_eq!(p, Palette::default());
    let e = palette::read(PaletteFormat::Json, br#"{"version": 2}"#).unwrap_err();
    assert!(e.to_string().contains("version 2 is not supported"), "{e}");
    for bad in [
        &b"[]"[..],
        b"{",
        br#"{"colors": [{"name": "x"}]}"#,
        br#"{"version": "1"}"#,
    ] {
        assert!(palette::read(PaletteFormat::Json, bad).is_err());
    }
    // Colors clamp like `Color::new`.
    let p = back!(
        PaletteFormat::Json,
        br#"{"colors": [{"color": {"r": 2, "g": -1, "b": 0.5, "a": 1}}]}"#,
    );
    assert_eq!(p.colors[0].color, Color::new(1.0, 0.0, 0.5, 1.0).unwrap());
}

#[test]
fn the_model_embeds_in_a_larger_document() {
    // The config store keeps palettes as plain serde values inside its own file.
    let doc = json!({
        "settings": {"theme": "dark"},
        "palettes": [{
            "name": "Kept",
            "future": {"x": 1},
            "colors": [{"name": "A", "color": {"r": 0.1, "g": 0.2, "b": 0.3, "a": 1.0}, "pin": true}]
        }]
    });
    let palettes: Vec<Palette> = serde_json::from_value(doc["palettes"].clone()).unwrap();
    assert_eq!(palettes[0].extra.get("future"), Some(&json!({"x": 1})));
    assert_eq!(palettes[0].colors[0].extra.get("pin"), Some(&json!(true)));
    assert_eq!(serde_json::to_value(&palettes).unwrap(), doc["palettes"]);
    // Shade JSON is the same value plus a version.
    let file: serde_json::Value =
        serde_json::from_slice(&out!(PaletteFormat::Json, &palettes[0])).unwrap();
    let mut want = doc["palettes"][0].clone();
    want["version"] = json!(1);
    assert_eq!(file, want);
}

#[test]
fn json_writer_never_repeats_a_known_key() {
    let mut p = sample();
    p.extra.insert("version".into(), json!(9));
    p.extra.insert("name".into(), json!("shadow"));
    let back = back!(PaletteFormat::Json, &out!(PaletteFormat::Json, &p));
    assert_eq!(back.name, "Brand");
    assert!(back.extra.is_empty());
}

// CSS and SCSS ----------------------------------------------------------------------------

fn css_sample() -> Palette {
    Palette::new(
        "My */ Theme",
        vec![
            PaletteEntry::new("Primary Blue", rgba(53, 132, 228, 255)),
            PaletteEntry::new("primary  blue!", rgba(0, 0, 0, 128)),
            PaletteEntry::new("", rgba(255, 255, 255, 255)),
            PaletteEntry::new("50% Gray", rgba(128, 128, 128, 255)),
            PaletteEntry::new("Café", rgba(1, 2, 3, 255)),
        ],
    )
}

#[test]
fn css_output_is_fixed() {
    let text = String::from_utf8(out!(PaletteFormat::Css, &css_sample())).unwrap();
    assert_eq!(
        text,
        "/* My * / Theme */\n:root {\n  --primary-blue: #3584E4;\n  --primary-blue-2: #00000080;\n  \
         --color-3: #FFFFFF;\n  --color-50-gray: #808080;\n  --caf: #010203;\n}\n"
    );
}

#[test]
fn scss_output_is_fixed() {
    let text = String::from_utf8(out!(PaletteFormat::Scss, &css_sample())).unwrap();
    assert_eq!(
        text,
        "// My * / Theme\n$primary-blue: #3584E4;\n$primary-blue-2: #00000080;\n$color-3: #FFFFFF;\n\
         $color-50-gray: #808080;\n$caf: #010203;\n"
    );
    let empty = String::from_utf8(out!(PaletteFormat::Scss, &Palette::default())).unwrap();
    assert_eq!(empty, "");
}

// Hex lists -------------------------------------------------------------------------------

#[test]
fn hex_round_trips_colors_and_alpha() {
    let mut p = sample();
    p.colors.push(PaletteEntry::new("", rgba(1, 2, 3, 4)));
    let bytes = out!(PaletteFormat::Hex, &p);
    assert_eq!(
        String::from_utf8(bytes.clone()).unwrap(),
        "#3584E4\n#2EC27E\n#000000\n#FFFFFF\n#01020304\n"
    );
    let back = back!(PaletteFormat::Hex, &bytes);
    assert_eq!(bytes8(&back), bytes8(&p));
    assert_eq!(back.name, "");
    assert!(names(&back).iter().all(|n| n.is_empty()));
}

#[test]
fn hex_reader_takes_lists_and_names() {
    let input = b"// header\n; paint style comment\n\n#fff, #000000;0x112233\n3584e4 Brand Blue\n  #abcd  \n";
    let p = back!(PaletteFormat::Hex, input);
    assert_eq!(
        bytes8(&p),
        [
            [255, 255, 255, 255],
            [0, 0, 0, 255],
            [0x11, 0x22, 0x33, 255],
            [0x35, 0x84, 0xE4, 255],
            [0xAA, 0xBB, 0xCC, 0xDD],
        ]
    );
    assert_eq!(names(&p), ["", "", "", "Brand Blue", ""]);
    let e = palette::read(PaletteFormat::Hex, b"#fff\nnot a color\n").unwrap_err();
    assert!(
        matches!(e, PaletteError::Invalid { ref at, .. } if at == "line 2"),
        "{e}"
    );
    assert!(palette::read(PaletteFormat::Hex, b"#12345\n").is_err());
}

// Caps ------------------------------------------------------------------------------------

#[test]
fn caps_are_enforced() {
    let too_big = vec![b'\n'; MAX_BYTES + 1];
    for f in PaletteFormat::ALL.into_iter().filter(|f| f.can_read()) {
        assert_eq!(
            palette::read(f, &too_big),
            Err(PaletteError::TooLarge),
            "{f:?}"
        );
    }
    let many = Palette::new(
        "",
        vec![PaletteEntry::new("", Color::BLACK); MAX_COLORS + 1],
    );
    for f in PaletteFormat::ALL {
        assert_eq!(
            palette::write(f, &many),
            Err(PaletteError::TooManyColors),
            "{f:?}"
        );
    }
    let mut at_cap = many.clone();
    at_cap.colors.pop();
    for f in PaletteFormat::ALL.into_iter().filter(|f| f.can_read()) {
        let bytes = out!(f, &at_cap);
        assert_eq!(back!(f, &bytes).colors.len(), MAX_COLORS, "{f:?}");
    }
    let gpl = format!("GIMP Palette\n{}", "1 2 3\n".repeat(MAX_COLORS + 1));
    assert_eq!(
        palette::read(PaletteFormat::Gpl, gpl.as_bytes()),
        Err(PaletteError::TooManyColors)
    );
    let hex = "#fff ".repeat(MAX_COLORS + 1);
    assert_eq!(
        palette::read(PaletteFormat::Hex, hex.as_bytes()),
        Err(PaletteError::TooManyColors)
    );
    let mut ase = Ase::new();
    for _ in 0..=MAX_COLORS {
        ase = ase.color("", b"Gray", &[0.0]);
    }
    assert_eq!(
        palette::read(PaletteFormat::Ase, &ase.bytes()),
        Err(PaletteError::TooManyColors)
    );
    let mut json_many = serde_json::to_value(&many).unwrap();
    json_many["version"] = json!(1);
    let e = palette::read(PaletteFormat::Json, json_many.to_string().as_bytes());
    assert_eq!(e, Err(PaletteError::TooManyColors));
}

#[test]
fn gpl_stays_byte_stable_with_long_names() {
    // The cut lands right after the space.
    let long = format!("{} tail", "n".repeat(MAX_NAME_CHARS - 1));
    let p = Palette::new(long.clone(), vec![PaletteEntry::new(long, Color::BLACK)]);
    let once = out!(PaletteFormat::Gpl, &p);
    let again = out!(PaletteFormat::Gpl, &back!(PaletteFormat::Gpl, &once));
    assert_eq!(again, once);
    // The cut at a space leaves no trailing space.
    let first = back!(PaletteFormat::Gpl, &once);
    assert_eq!(first.name, "n".repeat(MAX_NAME_CHARS - 1));
}

#[test]
fn long_names_are_cut() {
    let long = "n".repeat(MAX_NAME_CHARS + 50);
    let p = Palette::new(long.clone(), vec![PaletteEntry::new(long, Color::BLACK)]);
    for f in [PaletteFormat::Gpl, PaletteFormat::Json] {
        let back = back!(f, &out!(f, &p));
        assert_eq!(back.name.chars().count(), MAX_NAME_CHARS, "{f:?}");
        assert_eq!(back.colors[0].name.chars().count(), MAX_NAME_CHARS, "{f:?}");
    }
}

// Property tests --------------------------------------------------------------------------

fn name() -> BoxedStrategy<String> {
    prop_oneof![
        Just(String::new()),
        "[A-Za-z0-9 ]{1,20}".prop_map(|s| s.trim().to_owned()),
        any::<String>(),
    ]
    .boxed()
}

fn color8() -> impl Strategy<Value = Color> {
    any::<[u8; 4]>().prop_map(|[r, g, b, a]| Color::from_rgba8(r, g, b, a))
}

fn palette_of(names: BoxedStrategy<String>) -> impl Strategy<Value = Palette> {
    (
        names.clone(),
        prop::collection::vec((names, color8()), 0..20),
    )
        .prop_map(|(n, cs)| {
            Palette::new(
                n,
                cs.into_iter()
                    .map(|(n, c)| PaletteEntry::new(n, c))
                    .collect(),
            )
        })
}

/// A valid `.ase` or `.gpl` with a few bytes flipped, cut or inserted, to reach past the
/// header checks that random bytes rarely pass.
fn mutated(format: PaletteFormat) -> impl Strategy<Value = Vec<u8>> {
    (
        palette_of(name()),
        prop::collection::vec((any::<prop::sample::Index>(), any::<u8>(), 0u8..3), 1..8),
    )
        .prop_map(move |(p, edits)| {
            let mut bytes = palette::write(format, &p).unwrap_or_default();
            for (at, byte, op) in edits {
                if bytes.is_empty() {
                    bytes.push(byte);
                    continue;
                }
                let i = at.index(bytes.len());
                match op {
                    0 => bytes[i] = byte,
                    1 => bytes.truncate(i),
                    _ => bytes.insert(i, byte),
                }
            }
            bytes
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn readers_never_panic_on_random_bytes(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        for f in PaletteFormat::ALL {
            let _ = palette::read(f, &bytes);
        }
        let mut ase = b"ASEF\x00\x01\x00\x00".to_vec();
        ase.extend(&bytes);
        let _ = palette::read(PaletteFormat::Ase, &ase);
        let mut gpl = b"GIMP Palette\n".to_vec();
        gpl.extend(&bytes);
        let _ = palette::read(PaletteFormat::Gpl, &gpl);
    }

    #[test]
    fn readers_never_panic_on_random_text(text in any::<String>()) {
        let _ = palette::read(PaletteFormat::Gpl, format!("GIMP Palette\n{text}").as_bytes());
        let _ = palette::read(PaletteFormat::Hex, text.as_bytes());
        let _ = palette::read(PaletteFormat::Json, text.as_bytes());
    }

    #[test]
    fn ase_reader_never_panics_on_mutated_files(bytes in mutated(PaletteFormat::Ase)) {
        if let Ok(p) = palette::read(PaletteFormat::Ase, &bytes) {
            prop_assert!(p.colors.len() <= MAX_COLORS);
        }
    }

    #[test]
    fn gpl_reader_never_panics_on_mutated_files(bytes in mutated(PaletteFormat::Gpl)) {
        if let Ok(p) = palette::read(PaletteFormat::Gpl, &bytes) {
            prop_assert!(p.colors.len() <= MAX_COLORS);
        }
    }

    #[test]
    fn gpl_round_trips_any_palette(p in palette_of("[A-Za-z0-9][A-Za-z0-9 ]{0,18}[A-Za-z0-9]|".prop_map(String::from).boxed())) {
        let bytes = palette::write(PaletteFormat::Gpl, &p).unwrap();
        let back = palette::read(PaletteFormat::Gpl, &bytes).unwrap();
        prop_assert_eq!(&back.name, &p.name);
        prop_assert_eq!(names(&back), names(&p));
        let opaque: Vec<_> = bytes8(&p).into_iter().map(|[r, g, b, _]| [r, g, b, 255]).collect();
        prop_assert_eq!(bytes8(&back), opaque);
        prop_assert_eq!(palette::write(PaletteFormat::Gpl, &back).unwrap(), bytes);
    }

    #[test]
    fn ase_round_trips_any_palette(p in palette_of(name())) {
        let bytes = palette::write(PaletteFormat::Ase, &p).unwrap();
        let back = palette::read(PaletteFormat::Ase, &bytes).unwrap();
        let clean = |s: &str| s.replace('\0', "");
        prop_assert_eq!(&back.name, &clean(&p.name));
        let want: Vec<_> = p.colors.iter().map(|e| clean(&e.name)).collect();
        let got: Vec<_> = back.colors.iter().map(|e| e.name.clone()).collect();
        prop_assert_eq!(got, want);
        let opaque: Vec<_> = bytes8(&p).into_iter().map(|[r, g, b, _]| [r, g, b, 255]).collect();
        prop_assert_eq!(bytes8(&back), opaque);
    }

    #[test]
    fn json_round_trips_any_palette(p in palette_of(name())) {
        let bytes = palette::write(PaletteFormat::Json, &p).unwrap();
        prop_assert_eq!(palette::read(PaletteFormat::Json, &bytes).unwrap(), p);
    }

    #[test]
    fn hex_round_trips_any_colors(p in palette_of(Just(String::new()).boxed())) {
        let bytes = palette::write(PaletteFormat::Hex, &p).unwrap();
        let back = palette::read(PaletteFormat::Hex, &bytes).unwrap();
        prop_assert_eq!(bytes8(&back), bytes8(&p));
    }

    #[test]
    fn css_writers_never_panic(p in palette_of(name())) {
        for f in [PaletteFormat::Css, PaletteFormat::Scss] {
            let text = String::from_utf8(palette::write(f, &p).unwrap()).unwrap();
            prop_assert_eq!(text.matches(": #").count(), p.colors.len());
        }
    }
}
