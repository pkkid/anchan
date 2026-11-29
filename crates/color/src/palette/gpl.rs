//! GIMP palettes (`.gpl`).
//!
//! A text file: a `GIMP Palette` header line, optional `Name:`, `Columns:` and `Channels:`
//! lines, `#` comments, then one color per line as three 0-255 numbers and an optional name.
//! `Channels: RGBA` (written by some pixel art tools) adds a fourth number for alpha. The
//! writer always writes plain RGB, which every reader accepts, so alpha is dropped.

use super::{MAX_COLORS, Palette, PaletteEntry, PaletteError, PaletteFormat, one_line};
use shade_core::Color;

/// The first line of every `.gpl` file.
pub(super) const HEADER: &str = "GIMP Palette";

const FORMAT: PaletteFormat = PaletteFormat::Gpl;

pub(super) fn read(bytes: &[u8]) -> Result<Palette, PaletteError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    // Old palettes are often Latin-1; a lossy read keeps their colors and most of each name.
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim()));
    match lines.next() {
        Some((_, HEADER)) => {}
        _ => {
            return Err(PaletteError::invalid(
                FORMAT,
                "line 1",
                "missing the GIMP Palette header",
            ));
        }
    }
    let mut palette = Palette::default();
    let mut rgba = false;
    for (n, line) in lines {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with(|c: char| c.is_ascii_alphabetic()) {
            // A header line. Unknown keys (and a stray word) are skipped, as GIMP does.
            if let Some((key, value)) = line.split_once(':') {
                match key.trim().to_ascii_lowercase().as_str() {
                    "name" => palette.name = value.trim().to_owned(),
                    "channels" => rgba = value.trim().eq_ignore_ascii_case("rgba"),
                    _ => {}
                }
            }
            continue;
        }
        if palette.colors.len() >= MAX_COLORS {
            return Err(PaletteError::TooManyColors);
        }
        palette.colors.push(
            color_line(line, rgba)
                .map_err(|reason| PaletteError::invalid(FORMAT, format!("line {n}"), reason))?,
        );
    }
    Ok(palette)
}

/// `R G B [A] name...`, with the numbers split by whitespace.
fn color_line(line: &str, rgba: bool) -> Result<PaletteEntry, String> {
    let count = if rgba { 4 } else { 3 };
    let mut rest = line;
    let mut values = [255u8; 4];
    for (i, slot) in values.iter_mut().take(count).enumerate() {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (word, tail) = rest.split_at(end);
        if word.is_empty() {
            return Err(format!("expected {count} numbers, found {i}"));
        }
        *slot = word
            .parse::<u8>()
            .map_err(|_| format!("{word:?} is not a number from 0 to 255"))?;
        rest = tail;
    }
    let [r, g, b, a] = values;
    Ok(PaletteEntry::new(
        rest.trim(),
        Color::from_rgba8(r, g, b, a),
    ))
}

/// Writes the palette the way GIMP does: numbers right-aligned in three columns, then a tab
/// and the name. Lines end in `\n`.
pub(super) fn write(palette: &Palette) -> String {
    let mut out = format!(
        "{HEADER}\nName: {}\nColumns: 0\n#\n",
        one_line(&palette.name)
    );
    for entry in &palette.colors {
        let [r, g, b, _] = entry.color.to_rgba8();
        let name = one_line(&entry.name);
        out.push_str(&format!("{r:3} {g:3} {b:3}"));
        if !name.is_empty() {
            out.push('\t');
            out.push_str(&name);
        }
        out.push('\n');
    }
    out
}
