//! Palettes as pure data, and reading and writing them in the palette file formats.
//!
//! A [`Palette`] is a name and an ordered list of [`PaletteEntry`] values, each a name and a
//! [`Color`]. Both keep any JSON fields Shade does not know in `extra`, so a Shade JSON file
//! written by a newer version survives a load and save. The store, palette ids and the active
//! palette live in the engine; this module only turns bytes into a palette and back, and never
//! touches the file system.
//!
//! [`read`] and [`write`] dispatch on a [`PaletteFormat`]. Every reader is defensive: input
//! over [`MAX_BYTES`] or with more than [`MAX_COLORS`] colors fails with a clear
//! [`PaletteError`], names are cut to [`MAX_NAME_CHARS`] characters, and no input panics.

mod ase;
mod css;
mod gpl;
mod hex_list;
mod shade_json;

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use shade_core::{Color, Error};

/// The largest input any reader accepts, in bytes (16 MiB).
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

/// The most colors a palette may hold, read or written.
pub const MAX_COLORS: usize = 10_000;

/// The longest palette or color name kept, in characters. Longer names are cut.
pub const MAX_NAME_CHARS: usize = 256;

/// A named, ordered list of colors.
///
/// Serializes as `{"name": "Brand", "colors": [{"name": "Blue", "color": {...}}]}` plus any
/// fields in `extra`, which is the Shade JSON body without its `version`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Palette {
    /// The palette's name. Formats without one (hex lists, `.ase` without a single group)
    /// read it as empty, and the store names it from the file.
    #[serde(default)]
    pub name: String,
    /// The colors, in order.
    #[serde(default)]
    pub colors: Vec<PaletteEntry>,
    /// Fields Shade does not know, kept as they were read.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One named color in a palette.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PaletteEntry {
    /// The color's name. May be empty: formats without names read it so.
    #[serde(default)]
    pub name: String,
    /// The color.
    pub color: Color,
    /// Fields Shade does not know, kept as they were read.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl PaletteEntry {
    /// An entry with no extra fields.
    pub fn new(name: impl Into<String>, color: Color) -> Self {
        PaletteEntry {
            name: name.into(),
            color,
            extra: Map::new(),
        }
    }
}

impl Palette {
    /// A palette with no extra fields.
    pub fn new(name: impl Into<String>, colors: Vec<PaletteEntry>) -> Self {
        Palette {
            name: name.into(),
            colors,
            extra: Map::new(),
        }
    }
}

/// A palette file format. Serializes as its [`id`](PaletteFormat::id), which is what
/// `palette.import` and `palette.export` take as `format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PaletteFormat {
    /// GIMP palette, `.gpl`. Read and write.
    Gpl,
    /// Adobe Swatch Exchange, `.ase`. Read and write.
    Ase,
    /// Shade JSON, `.json`. Read and write, lossless.
    Json,
    /// CSS custom properties in `:root`, `.css`. Write only.
    Css,
    /// SCSS variables, `.scss`. Write only.
    Scss,
    /// One hex color per line, `.txt` or `.hex`. Read and write.
    Hex,
}

impl PaletteFormat {
    /// Every format, in menu order.
    pub const ALL: [PaletteFormat; 6] = [
        PaletteFormat::Gpl,
        PaletteFormat::Ase,
        PaletteFormat::Json,
        PaletteFormat::Css,
        PaletteFormat::Scss,
        PaletteFormat::Hex,
    ];

    /// The stable id.
    pub const fn id(self) -> &'static str {
        match self {
            PaletteFormat::Gpl => "gpl",
            PaletteFormat::Ase => "ase",
            PaletteFormat::Json => "json",
            PaletteFormat::Css => "css",
            PaletteFormat::Scss => "scss",
            PaletteFormat::Hex => "hex",
        }
    }

    /// The label file dialogs show.
    pub const fn label(self) -> &'static str {
        match self {
            PaletteFormat::Gpl => "GIMP palette",
            PaletteFormat::Ase => "Adobe Swatch Exchange",
            PaletteFormat::Json => "Shade JSON",
            PaletteFormat::Css => "CSS variables",
            PaletteFormat::Scss => "SCSS variables",
            PaletteFormat::Hex => "Hex list",
        }
    }

    /// The file extension written on export, without the dot.
    pub const fn extension(self) -> &'static str {
        match self {
            PaletteFormat::Gpl => "gpl",
            PaletteFormat::Ase => "ase",
            PaletteFormat::Json => "json",
            PaletteFormat::Css => "css",
            PaletteFormat::Scss => "scss",
            PaletteFormat::Hex => "txt",
        }
    }

    /// Whether [`read`] accepts this format. CSS and SCSS are export only.
    pub const fn can_read(self) -> bool {
        !matches!(self, PaletteFormat::Css | PaletteFormat::Scss)
    }

    /// The format with this id, if any.
    pub fn from_id(id: &str) -> Option<PaletteFormat> {
        PaletteFormat::ALL.into_iter().find(|f| f.id() == id)
    }

    /// The format a file extension (without the dot, any case) names, if any. `txt` and
    /// `hex` are both hex lists.
    pub fn from_extension(ext: &str) -> Option<PaletteFormat> {
        let ext = ext.to_ascii_lowercase();
        match ext.as_str() {
            "txt" | "hex" => Some(PaletteFormat::Hex),
            other => PaletteFormat::ALL
                .into_iter()
                .find(|f| f.extension() == other),
        }
    }

    /// The readable format these bytes look like: the `ASEF` signature, a `GIMP Palette`
    /// header, a JSON object, or else a hex list. Leading whitespace and a UTF-8 byte order
    /// mark are skipped.
    pub fn sniff(bytes: &[u8]) -> PaletteFormat {
        if bytes.starts_with(ase::SIGNATURE) {
            return PaletteFormat::Ase;
        }
        let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let start = text
            .iter()
            .position(|b| !b.is_ascii_whitespace())
            .unwrap_or(text.len());
        let text = text.get(start..).unwrap_or_default();
        if text.starts_with(gpl::HEADER.as_bytes()) {
            PaletteFormat::Gpl
        } else if text.starts_with(b"{") {
            PaletteFormat::Json
        } else {
            PaletteFormat::Hex
        }
    }
}

/// Why a palette could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteError {
    /// The input is over [`MAX_BYTES`].
    TooLarge,
    /// The palette holds more than [`MAX_COLORS`] colors.
    TooManyColors,
    /// The format cannot be read (CSS and SCSS are export only).
    WriteOnly(PaletteFormat),
    /// The input is not valid in the format. `at` says where: a line, a byte offset or a
    /// JSON position.
    Invalid {
        /// The format being read.
        format: PaletteFormat,
        /// Where the problem is, such as `"line 4"`.
        at: String,
        /// What is wrong.
        reason: String,
    },
}

impl PaletteError {
    pub(crate) fn invalid(
        format: PaletteFormat,
        at: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        PaletteError::Invalid {
            format,
            at: at.into(),
            reason: reason.into(),
        }
    }
}

impl fmt::Display for PaletteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PaletteError::TooLarge => write!(f, "the palette file is over {MAX_BYTES} bytes"),
            PaletteError::TooManyColors => {
                write!(f, "the palette has more than {MAX_COLORS} colors")
            }
            PaletteError::WriteOnly(format) => {
                write!(
                    f,
                    "{} files can be exported but not imported",
                    format.label()
                )
            }
            PaletteError::Invalid { format, at, reason } => {
                write!(f, "not a valid {} file at {at}: {reason}", format.label())
            }
        }
    }
}

impl std::error::Error for PaletteError {}

impl From<PaletteError> for Error {
    fn from(e: PaletteError) -> Self {
        Error::bad_params(e.to_string())
    }
}

/// Reads a palette from `bytes` in `format`.
pub fn read(format: PaletteFormat, bytes: &[u8]) -> Result<Palette, PaletteError> {
    if bytes.len() > MAX_BYTES {
        return Err(PaletteError::TooLarge);
    }
    let mut palette = match format {
        PaletteFormat::Gpl => gpl::read(bytes)?,
        PaletteFormat::Ase => ase::read(bytes)?,
        PaletteFormat::Json => shade_json::read(bytes)?,
        PaletteFormat::Hex => hex_list::read(bytes)?,
        PaletteFormat::Css | PaletteFormat::Scss => return Err(PaletteError::WriteOnly(format)),
    };
    if palette.colors.len() > MAX_COLORS {
        return Err(PaletteError::TooManyColors);
    }
    cut_name(&mut palette.name);
    for entry in &mut palette.colors {
        cut_name(&mut entry.name);
    }
    Ok(palette)
}

/// Writes `palette` in `format`. The output is deterministic: the same palette always gives
/// the same bytes. Fails only when the palette has more than [`MAX_COLORS`] colors.
pub fn write(format: PaletteFormat, palette: &Palette) -> Result<Vec<u8>, PaletteError> {
    if palette.colors.len() > MAX_COLORS {
        return Err(PaletteError::TooManyColors);
    }
    Ok(match format {
        PaletteFormat::Gpl => gpl::write(palette).into_bytes(),
        PaletteFormat::Ase => ase::write(palette),
        PaletteFormat::Json => shade_json::write(palette),
        PaletteFormat::Css => css::write(palette, css::Flavor::Css).into_bytes(),
        PaletteFormat::Scss => css::write(palette, css::Flavor::Scss).into_bytes(),
        PaletteFormat::Hex => hex_list::write(palette).into_bytes(),
    })
}

/// Cuts a name to [`MAX_NAME_CHARS`] characters, dropping whitespace the cut leaves at the end.
fn cut_name(name: &mut String) {
    if let Some((i, _)) = name.char_indices().nth(MAX_NAME_CHARS) {
        name.truncate(i);
        name.truncate(name.trim_end().len());
    }
}

/// A name made safe for a one-line text format: control characters (newlines and tabs among
/// them) become spaces, the ends are trimmed, and it is cut as the readers cut it, so writing
/// what was read gives the same bytes.
fn one_line(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut s = s.trim().to_owned();
    cut_name(&mut s);
    s
}

/// Reads hex digits (3, 4, 6 or 8, with an optional `#` or `0x`) as a color.
fn parse_hex(token: &str) -> Option<Color> {
    let t = token
        .strip_prefix('#')
        .or_else(|| token.strip_prefix("0x"))
        .or_else(|| token.strip_prefix("0X"))
        .unwrap_or(token);
    if !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |i: usize| t.get(i..=i).and_then(|d| u8::from_str_radix(d, 16).ok());
    let pair = |i: usize| t.get(i..i + 2).and_then(|d| u8::from_str_radix(d, 16).ok());
    let [r, g, b, a] = match t.len() {
        3 | 4 => {
            let short = |i: usize| digit(i).map(|d| d * 17);
            let a = if t.len() == 4 { short(3)? } else { 255 };
            [short(0)?, short(1)?, short(2)?, a]
        }
        6 | 8 => {
            let a = if t.len() == 8 { pair(6)? } else { 255 };
            [pair(0)?, pair(2)?, pair(4)?, a]
        }
        _ => return None,
    };
    Some(Color::from_rgba8(r, g, b, a))
}
