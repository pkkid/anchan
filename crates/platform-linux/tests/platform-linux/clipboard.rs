//! `LinuxClipboard` over a fake `Selection`: conversion, size caps and error codes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use shade_core::{Color, Error, ErrorCode};
use shade_platform::image::MAX_PIXELS;
use shade_platform::{Clipboard, ClipboardData, RgbaImage};
use shade_platform_linux::clipboard::{
    MAX_BYTES, choose, decode, encode, file_uri, files_of, format,
};
use shade_platform_linux::{LinuxClipboard, Offer, Selection};

/// An in-memory selection. Clones share state, like two apps on one desktop.
#[derive(Debug, Clone, Default)]
struct Fake {
    state: Arc<Mutex<State>>,
}

#[derive(Debug, Default)]
struct State {
    offers: BTreeMap<String, Vec<u8>>,
    /// Formats listed but refused on fetch, like an owner that lies about its targets.
    refused: Vec<String>,
    /// An error every call returns, like a missing display.
    fail: Option<Error>,
    limits: Vec<usize>,
}

impl Fake {
    fn holding(pairs: &[(&str, &[u8])]) -> Fake {
        let f = Fake::default();
        for (k, v) in pairs {
            f.lock().offers.insert(k.to_string(), v.to_vec());
        }
        f
    }

    fn failing(code: ErrorCode) -> Fake {
        let f = Fake::default();
        f.lock().fail = Some(Error::new(code, "fake failure"));
        f
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn offers(&self) -> BTreeMap<String, Vec<u8>> {
        self.lock().offers.clone()
    }
}

impl Selection for Fake {
    fn formats(&mut self) -> Result<Vec<String>, Error> {
        let s = self.lock();
        match &s.fail {
            Some(e) => Err(e.clone()),
            None => Ok(s.offers.keys().cloned().collect()),
        }
    }

    fn fetch(&mut self, format: &str, limit: usize) -> Result<Option<Vec<u8>>, Error> {
        let mut s = self.lock();
        if let Some(e) = &s.fail {
            return Err(e.clone());
        }
        s.limits.push(limit);
        if s.refused.iter().any(|f| f == format) {
            return Ok(None);
        }
        Ok(s.offers.get(format).cloned())
    }

    fn offer(&mut self, offers: Vec<Offer>) -> Result<(), Error> {
        let mut s = self.lock();
        if let Some(e) = &s.fail {
            return Err(e.clone());
        }
        s.offers = offers
            .into_iter()
            .map(|o| (o.format, o.bytes.to_vec()))
            .collect();
        Ok(())
    }
}

fn clipboard(fake: &Fake) -> LinuxClipboard<Fake> {
    LinuxClipboard::with_selection(fake.clone())
}

fn image() -> Result<RgbaImage, Error> {
    let mut px = Vec::new();
    for i in 0..12u8 {
        px.extend([i, 255 - i, i.wrapping_mul(20), 128 + i]);
    }
    RgbaImage::new(4, 3, px)
}

#[test]
fn text_round_trips_and_offers_utf8() {
    let fake = Fake::default();
    let mut cb = clipboard(&fake);
    cb.write(ClipboardData::Text("#3584e4".into())).unwrap();
    let offered: Vec<String> = fake.offers().into_keys().collect();
    for f in [
        format::UTF8_STRING,
        format::TEXT_UTF8,
        format::TEXT_PLAIN,
        format::STRING,
    ] {
        assert!(
            offered.iter().any(|o| o == f),
            "{f} missing from {offered:?}"
        );
    }
    assert_eq!(
        cb.read().unwrap(),
        Some(ClipboardData::Text("#3584e4".into()))
    );
}

#[test]
fn non_ascii_text_is_offered_only_as_utf8() {
    let fake = Fake::default();
    let mut cb = clipboard(&fake);
    let text = "oklch(62.8% 0.26 29.2°) ✓";
    cb.write(ClipboardData::Text(text.into())).unwrap();
    let offers = fake.offers();
    assert_eq!(
        offers.keys().map(String::as_str).collect::<Vec<_>>(),
        [format::UTF8_STRING, format::TEXT_UTF8]
    );
    assert_eq!(offers[format::TEXT_UTF8], text.as_bytes());
    assert_eq!(cb.read().unwrap(), Some(ClipboardData::Text(text.into())));
}

#[test]
fn image_round_trips_as_png() {
    let fake = Fake::default();
    let mut cb = clipboard(&fake);
    cb.write(ClipboardData::Image(image().unwrap())).unwrap();
    let offers = fake.offers();
    assert_eq!(offers.keys().collect::<Vec<_>>(), [format::PNG]);
    assert_eq!(
        RgbaImage::from_png(&offers[format::PNG]).unwrap(),
        image().unwrap()
    );
    assert_eq!(
        cb.read().unwrap(),
        Some(ClipboardData::Image(image().unwrap()))
    );
}

#[test]
fn an_empty_clipboard_reads_none() {
    assert_eq!(clipboard(&Fake::default()).read().unwrap(), None);
}

#[test]
fn unknown_formats_read_none() {
    let fake = Fake::holding(&[("application/x-other", b"data")]);
    assert_eq!(clipboard(&fake).read().unwrap(), None);
}

#[test]
fn an_owner_that_refuses_reads_none() {
    let fake = Fake::holding(&[(format::UTF8_STRING, b"x")]);
    fake.lock().refused = vec![format::UTF8_STRING.into()];
    assert_eq!(clipboard(&fake).read().unwrap(), None);
}

#[test]
fn image_wins_over_text_when_both_are_offered() {
    let png = image().unwrap().to_png().unwrap();
    let fake = Fake::holding(&[(format::UTF8_STRING, b"alt text"), (format::PNG, &png)]);
    assert_eq!(
        clipboard(&fake).read().unwrap(),
        Some(ClipboardData::Image(image().unwrap()))
    );
}

#[test]
fn a_file_manager_copy_reads_as_files() {
    let fake = Fake::holding(&[
        (
            format::GNOME_FILES,
            b"copy\nfile:///tmp/a.png\nfile:///tmp/my%20shot.png",
        ),
        (
            format::URI_LIST,
            b"file:///tmp/a.png\r\nfile:///tmp/my%20shot.png\r\n",
        ),
        (format::UTF8_STRING, b"/tmp/a.png\n/tmp/my shot.png"),
    ]);
    assert_eq!(
        clipboard(&fake).read().unwrap(),
        Some(ClipboardData::Files(vec![
            PathBuf::from("/tmp/a.png"),
            PathBuf::from("/tmp/my shot.png"),
        ]))
    );
}

#[test]
fn files_round_trip_through_the_selection() {
    let fake = Fake::default();
    let files = ClipboardData::Files(vec![
        PathBuf::from("/tmp/shade M3.3/shot #1.png"),
        PathBuf::from("/home/u/caf\u{e9}%.png"),
    ]);
    clipboard(&fake).write(files.clone()).unwrap();
    let offers = fake.offers();
    assert_eq!(
        // The fake keeps offers sorted by name.
        offers.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            format::UTF8_STRING,
            format::TEXT_UTF8,
            format::URI_LIST,
            format::GNOME_FILES,
        ]
    );
    assert_eq!(
        offers[format::GNOME_FILES],
        b"copy\nfile:///tmp/shade%20M3.3/shot%20%231.png\nfile:///home/u/caf%C3%A9%25.png"
    );
    assert_eq!(
        offers[format::URI_LIST],
        b"file:///tmp/shade%20M3.3/shot%20%231.png\r\nfile:///home/u/caf%C3%A9%25.png\r\n"
    );
    assert_eq!(
        offers[format::UTF8_STRING],
        "/tmp/shade M3.3/shot #1.png\n/home/u/caf\u{e9}%.png".as_bytes()
    );
    // A second app reads the same files back.
    assert_eq!(clipboard(&fake.clone()).read().unwrap(), Some(files));
}

#[test]
fn a_bare_uri_list_reads_as_files() {
    let fake = Fake::holding(&[(
        format::URI_LIST,
        b"# a comment\r\nfile://localhost/tmp/a.png\r\n\r\nfile:///tmp/b.png",
    )]);
    assert_eq!(
        clipboard(&fake).read().unwrap(),
        Some(ClipboardData::Files(vec![
            PathBuf::from("/tmp/a.png"),
            PathBuf::from("/tmp/b.png"),
        ]))
    );
}

#[test]
fn remote_and_broken_uris_are_skipped_and_a_copy_of_none_reads_none() {
    let fake = Fake::holding(&[(
        format::GNOME_FILES,
        b"cut\nsftp://host/a.png\nfile:///tmp/bad%zz\nfile:///tmp/nul%00\nfile:relative\nfile:///tmp/ok.png",
    )]);
    assert_eq!(
        clipboard(&fake).read().unwrap(),
        Some(ClipboardData::Files(vec![PathBuf::from("/tmp/ok.png")]))
    );
    let fake = Fake::holding(&[
        (format::GNOME_FILES, b"copy\nsmb://server/share/a.png"),
        (format::UTF8_STRING, b"smb://server/share/a.png"),
    ]);
    assert_eq!(clipboard(&fake).read().unwrap(), None);
}

#[test]
fn files_win_over_an_image_offered_beside_them() {
    let png = image().unwrap().to_png().unwrap();
    let fake = Fake::holding(&[
        (format::URI_LIST, b"file:///tmp/a.png"),
        (format::PNG, &png),
    ]);
    assert_eq!(
        clipboard(&fake).read().unwrap(),
        Some(ClipboardData::Files(vec![PathBuf::from("/tmp/a.png")]))
    );
}

#[test]
fn file_uris_escape_reserved_bytes() {
    assert_eq!(
        file_uri(Path::new("/a b/c?d#e%f")).unwrap(),
        "file:///a%20b/c%3Fd%23e%25f"
    );
    assert_eq!(
        files_of("copy\nfile:///a%20b/c%3Fd%23e%25f"),
        [PathBuf::from("/a b/c?d#e%f")]
    );
}

#[test]
fn a_copied_link_reads_as_text() {
    let url = b"https://example.com/";
    let fake = Fake::holding(&[("text/uri-list", url), (format::UTF8_STRING, url)]);
    assert_eq!(
        clipboard(&fake).read().unwrap(),
        Some(ClipboardData::Text("https://example.com/".into()))
    );
}

#[test]
fn writing_no_files_or_a_relative_path_is_bad_params_and_leaves_the_clipboard() {
    let fake = Fake::holding(&[(format::UTF8_STRING, b"keep")]);
    for files in [vec![], vec![PathBuf::from("shot.png")]] {
        let err = clipboard(&fake)
            .write(ClipboardData::Files(files))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::BadParams);
    }
    assert_eq!(fake.offers()[format::UTF8_STRING], b"keep");
}

#[test]
fn non_image_data_under_png_is_io() {
    let fake = Fake::holding(&[(format::PNG, b"<html>not a png</html>")]);
    let err = clipboard(&fake).read().unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
}

#[test]
fn an_image_over_the_pixel_cap_is_io_before_decoding() {
    // A valid PNG header claiming 65536 x 65536 pixels, over MAX_PIXELS.
    let side: u32 = 1 << 16;
    assert!(u64::from(side) * u64::from(side) > MAX_PIXELS);
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = b"IHDR".to_vec();
    ihdr.extend(side.to_be_bytes());
    ihdr.extend(side.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    png.extend(13u32.to_be_bytes());
    png.extend(&ihdr);
    png.extend(crc32(&ihdr).to_be_bytes());
    // The decoder reads the header up to the first IDAT, so give it one.
    let idat = b"IDAT\x78\x9c".to_vec();
    png.extend(2u32.to_be_bytes());
    png.extend(&idat);
    png.extend(crc32(&idat).to_be_bytes());
    let fake = Fake::holding(&[(format::PNG, &png)]);
    let err = clipboard(&fake).read().unwrap_err();
    assert_eq!(err.code, ErrorCode::Io, "{err:?}");
    assert!(err.message.contains("pixel limit"), "{}", err.message);
}

#[test]
fn data_over_the_byte_cap_is_io() {
    // The fake ignores the limit it is given, so the clipboard's own check is what fails.
    struct Huge;
    impl Selection for Huge {
        fn formats(&mut self) -> Result<Vec<String>, Error> {
            Ok(vec![format::UTF8_STRING.into()])
        }
        fn fetch(&mut self, _: &str, limit: usize) -> Result<Option<Vec<u8>>, Error> {
            assert_eq!(limit, MAX_BYTES);
            Ok(Some(vec![b'a'; MAX_BYTES + 1]))
        }
        fn offer(&mut self, _: Vec<Offer>) -> Result<(), Error> {
            Ok(())
        }
    }
    let err = LinuxClipboard::with_selection(Huge).read().unwrap_err();
    assert_eq!(err.code, ErrorCode::Io);
}

#[test]
fn reads_pass_the_byte_cap_to_the_selection() {
    let fake = Fake::holding(&[(format::UTF8_STRING, b"x")]);
    clipboard(&fake).read().unwrap();
    assert_eq!(fake.lock().limits, [MAX_BYTES]);
}

#[test]
fn selection_errors_pass_through_unchanged() {
    for code in [ErrorCode::Unsupported, ErrorCode::Io] {
        let fake = Fake::failing(code);
        let mut cb = clipboard(&fake);
        assert_eq!(cb.read().unwrap_err().code, code);
        assert_eq!(
            cb.write(ClipboardData::Text("x".into())).unwrap_err().code,
            code
        );
    }
}

#[test]
fn legacy_text_formats_decode() {
    // STRING is Latin-1; text/plain is UTF-8 when it parses and Latin-1 otherwise.
    assert_eq!(
        decode(format::STRING, &[0x63, 0x61, 0x66, 0xe9]).unwrap(),
        ClipboardData::Text("café".into())
    );
    assert_eq!(
        decode(format::TEXT_PLAIN, "café".as_bytes()).unwrap(),
        ClipboardData::Text("café".into())
    );
    assert_eq!(
        decode(format::TEXT_PLAIN, &[0xe9]).unwrap(),
        ClipboardData::Text("é".into())
    );
    // Broken UTF-8 under a UTF-8 name is replaced, never an error.
    assert_eq!(
        decode(format::UTF8_STRING, &[b'a', 0xff]).unwrap(),
        ClipboardData::Text("a\u{fffd}".into())
    );
    assert_eq!(
        decode("application/x-other", b"").unwrap_err().code,
        ErrorCode::Unsupported
    );
}

#[test]
fn choose_prefers_png_then_utf8() {
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(choose(&names(&[])), None);
    assert_eq!(
        choose(&names(&[format::STRING, format::TEXT_UTF8])),
        Some(format::TEXT_UTF8)
    );
    assert_eq!(
        choose(&names(&[format::STRING, format::PNG])),
        Some(format::PNG)
    );
    assert_eq!(choose(&names(&[format::STRING])), Some(format::STRING));
    // A copied link is text; a list alone or a GNOME file copy is files.
    assert_eq!(
        choose(&names(&[format::URI_LIST, format::UTF8_STRING])),
        Some(format::UTF8_STRING)
    );
    assert_eq!(
        choose(&names(&[format::URI_LIST, format::PNG])),
        Some(format::URI_LIST)
    );
    assert_eq!(
        choose(&names(&[format::UTF8_STRING, format::GNOME_FILES])),
        Some(format::GNOME_FILES)
    );
}

#[test]
fn every_text_offer_shares_one_buffer() {
    let offers = encode(&ClipboardData::Text("abc".into())).unwrap();
    assert!(
        offers
            .windows(2)
            .all(|w| Arc::ptr_eq(&w[0].bytes, &w[1].bytes))
    );
}

#[test]
fn a_filled_image_survives_the_trip() {
    let img = RgbaImage::filled(64, 64, Color::from_rgba8(53, 132, 228, 255)).unwrap();
    let fake = Fake::default();
    let mut cb = clipboard(&fake);
    cb.write(ClipboardData::Image(img.clone())).unwrap();
    assert_eq!(cb.read().unwrap(), Some(ClipboardData::Image(img)));
}

#[cfg(unix)]
#[test]
fn an_overlong_format_name_is_io_not_a_panic() {
    use shade_platform_linux::X11Selection;
    // Checked before connecting, so the display named here is never reached.
    let name = "x".repeat(usize::from(u16::MAX) + 1);
    let mut sel = X11Selection::with_display(":9999");
    assert_eq!(sel.fetch(&name, 16).unwrap_err().code, ErrorCode::Io);
    let offer = Offer::new(name, b"x".to_vec());
    assert_eq!(sel.offer(vec![offer]).unwrap_err().code, ErrorCode::Io);
}

#[cfg(unix)]
#[test]
fn no_x11_display_is_unsupported() {
    use shade_platform_linux::X11Selection;
    for name in [":9999", "not a display name"] {
        let mut cb = LinuxClipboard::with_selection(X11Selection::with_display(name));
        assert_eq!(
            cb.read().unwrap_err().code,
            ErrorCode::Unsupported,
            "{name}"
        );
        let err = cb.write(ClipboardData::Text("x".into())).unwrap_err();
        assert_eq!(err.code, ErrorCode::Unsupported, "{name}");
    }
}

/// CRC-32 (ISO-HDLC), enough to build a PNG header by hand.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
