//! The `.shade` file: byte-for-byte round trips, and hostile files refused without panics.
#![cfg(test)]

use proptest::prelude::*;
use shade_core::testing::proptest_cases;
use shade_core::{AnnotationId, Color, ErrorCode, Point, RgbaImage};
use shade_doc::style::NumberStyle;
use shade_doc::{Annotation, Document, EmbeddedImage, Op, Shape};

use crate::ops::document;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(proptest_cases()))]

    #[test]
    fn shade_files_round_trip_byte_for_byte(doc in document()) {
        let bytes = doc.to_shade().unwrap();
        let back = Document::from_shade(&bytes).unwrap();
        prop_assert_eq!(&back, &doc);
        prop_assert_eq!(back.to_shade().unwrap(), bytes);
    }

    #[test]
    fn mangled_files_never_panic(
        doc in document(),
        cut in any::<prop::sample::Index>(),
        flips in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8),
    ) {
        let mut bytes = doc.to_shade().unwrap();
        for (at, b) in flips {
            let i = at.index(bytes.len());
            bytes[i] = b;
        }
        // Either it still reads (a harmless byte), or it fails as bad params.
        if let Err(e) = Document::from_shade(&bytes) {
            prop_assert_eq!(e.code, ErrorCode::BadParams);
        }
        let short = &bytes[..cut.index(bytes.len())];
        prop_assert_eq!(Document::from_shade(short).unwrap_err().code, ErrorCode::BadParams);
    }
}

fn sample() -> Document {
    let mut doc =
        Document::new(RgbaImage::filled(3, 2, Color::from_rgba8(1, 2, 3, 255)).unwrap()).unwrap();
    doc.apply(Op::Add {
        index: 0,
        annotation: Annotation {
            id: AnnotationId::new(7).unwrap(),
            shape: Shape::Number {
                center: Point::new(1.5, 1.0).unwrap(),
                style: NumberStyle::default(),
            },
        },
    })
    .unwrap();
    doc
}

fn text() -> String {
    String::from_utf8(sample().to_shade().unwrap()).unwrap()
}

#[test]
fn the_format_is_tagged_and_versioned() {
    let t = text();
    assert!(
        t.starts_with(r#"{"format":"shade","version":1,"source":"iVBORw0KGgo"#),
        "{t}"
    );
    assert!(
        t.contains(r#""annotations":[{"id":7,"shape":{"kind":"number","center":{"x":1.5,"y":1.0}"#),
        "{t}"
    );
}

#[test]
fn hostile_files_are_refused() {
    let t = text();
    let swaps = [
        (r#""version":1"#, r#""version":2"#),
        (r#""version":1"#, r#""version":-1"#),
        (r#""format":"shade""#, r#""format":"other""#),
        (r#""rotation":0"#, r#""rotation":4"#),
        (r#""rotation":0"#, r#""rotation":0,"extra":true"#),
        (r#""id":7"#, r#""id":9007199254740992"#),
        (r#""id":7"#, r#""id":-7"#),
        (r#""x":1.5"#, r#""x":1e999"#),
        (r#""x":1.5"#, r#""x":1e300"#),
        (r#""x":1.5"#, r#""x":"1.5""#),
        (r#""kind":"number""#, r#""kind":"laser""#),
        (
            r#""crop":{"shot":null"#,
            r#""crop":{"shot":{"x":0,"y":0,"width":4,"height":1}"#,
        ),
        (
            r#""crop":{"shot":null"#,
            r#""crop":{"shot":{"x":0,"y":0,"width":0,"height":1}"#,
        ),
        (r#""source":"iVBOR"#, r#""source":"!!!!"#),
        (r#""source":"iVBOR"#, r#""source":"iVBOX"#),
        (r#""padding":0.0"#, r#""padding":100.5"#),
    ];
    for (from, to) in swaps {
        assert!(t.contains(from), "{from}");
        let bad = t.replacen(from, to, 1);
        let err = Document::from_shade(bad.as_bytes()).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams, "{to}: {err}");
    }
    // Duplicate ids.
    let a = r#"{"id":7,"shape":{"kind":"number","center":{"x":1.5,"y":1.0},"style":"#;
    let i = t.find(a).unwrap();
    let end = t[i..].find("}}}").unwrap() + i + 3;
    let one = &t[i..end];
    let twice = t.replacen(one, &format!("{one},{one}"), 1);
    assert!(Document::from_shade(twice.as_bytes()).is_err());
    let thrice_other = t.replacen(
        one,
        &format!("{one},{}", one.replacen("\"id\":7", "\"id\":8", 1)),
        1,
    );
    assert!(Document::from_shade(thrice_other.as_bytes()).is_ok());
    for junk in [
        &b""[..],
        b"null",
        b"[]",
        b"{}",
        b"\xff\xfe",
        b"{\"format\":\"shade\"",
    ] {
        assert_eq!(
            Document::from_shade(junk).unwrap_err().code,
            ErrorCode::BadParams
        );
    }
}

#[test]
fn deep_nesting_is_refused_not_overflowed() {
    let deep = "[".repeat(100_000);
    assert_eq!(
        Document::from_shade(deep.as_bytes()).unwrap_err().code,
        ErrorCode::BadParams
    );
}

#[test]
fn foreign_png_bytes_are_kept_exactly() {
    // A grayscale PNG that Shade's own encoder would never write.
    let mut png_bytes = Vec::new();
    {
        let mut e = png::Encoder::new(&mut png_bytes, 2, 1);
        e.set_color(png::ColorType::Grayscale);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().unwrap();
        w.write_image_data(&[10, 200]).unwrap();
        w.finish().unwrap();
    }
    let source = EmbeddedImage::from_png(png_bytes.clone()).unwrap();
    assert_eq!(
        source.image().pixel(1, 0).unwrap().to_rgba8(),
        [200, 200, 200, 255]
    );
    let doc = Document::from_source(source);
    let bytes = doc.to_shade().unwrap();
    let back = Document::from_shade(&bytes).unwrap();
    assert_eq!(back.source().png(), &png_bytes[..]);
    assert_eq!(back.to_shade().unwrap(), bytes);
    assert!(EmbeddedImage::from_png(b"nope".to_vec()).is_err());
}
