//! Plain hex lists (`.txt`, `.hex`): one color per line.
//!
//! The writer puts one `#RRGGBB` (or `#RRGGBBAA` when not opaque) on each line and nothing
//! else, so the file works anywhere a hex list does; names are not written. The reader takes
//! each line as either colors split by whitespace, commas or semicolons, or one color followed
//! by its name. `#` alone is not a comment marker (it starts a color), but lines starting with
//! `//` or `;` are comments, and blank lines are skipped.

use super::{MAX_COLORS, Palette, PaletteEntry, PaletteError, PaletteFormat, parse_hex};
use crate::format::Format;

const FORMAT: PaletteFormat = PaletteFormat::Hex;

pub(super) fn read(bytes: &[u8]) -> Result<Palette, PaletteError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    let mut palette = Palette::default();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") || line.starts_with(';') {
            continue;
        }
        let tokens: Vec<&str> = line
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter(|t| !t.is_empty())
            .collect();
        let all: Option<Vec<_>> = tokens.iter().map(|t| parse_hex(t)).collect();
        let entries = match all {
            Some(colors) => colors
                .into_iter()
                .map(|c| PaletteEntry::new("", c))
                .collect(),
            None => {
                let end = line.find(char::is_whitespace).unwrap_or(line.len());
                let (first, name) = line.split_at(end);
                let color = parse_hex(first.trim_end_matches([',', ';'])).ok_or_else(|| {
                    PaletteError::invalid(
                        FORMAT,
                        format!("line {}", i + 1),
                        format!("{first:?} is not a hex color"),
                    )
                })?;
                vec![PaletteEntry::new(name.trim(), color)]
            }
        };
        if palette.colors.len() + entries.len() > MAX_COLORS {
            return Err(PaletteError::TooManyColors);
        }
        palette.colors.extend(entries);
    }
    Ok(palette)
}

pub(super) fn write(palette: &Palette) -> String {
    let mut out = String::new();
    for entry in &palette.colors {
        out.push_str(&Format::Hex.write(entry.color));
        out.push('\n');
    }
    out
}
