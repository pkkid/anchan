//! The lenient parser behind the Pick text field, `pick.parse` and Paste Color.
//!
//! [`parse`] reads whatever a user pastes and finds the color in it. It tries, in order:
//!
//! 1. a function anywhere in the text: `rgb()`, `rgba()`, `hsl()`, `hsla()`, `hsv()`,
//!    `hsva()`, `hsb()`, `hsba()`, `oklch()`, `cmyk()` or `cmyka()`;
//! 2. labelled channels: `r: 255 g: 128 b: 0`, `red=1.0, green=0.5, blue=0`, `h 30 s 100% l 50%`;
//! 3. hex with a `#` or `0x` prefix anywhere in the text (3, 4, 6 or 8 digits);
//! 4. a bare list of 3 or 4 numbers: `255, 128, 0`, `1.0 0.5 0`, `30° 100% 50%`;
//! 5. bare hex: 6 or 8 digits anywhere, or 3 or 4 digits as the whole text, unless the text
//!    holds a color function (`rgb(123456)` is an error, not `#123456`).
//!
//! Numbers take `%` and `deg`/`°` suffixes. RGB channels without `%` are on the 0-1 scale when
//! every one is at most 1 and at least one has a decimal point, and on 0-255 otherwise.
//! Saturation, lightness, value and CMYK channels without `%` are on 0-1 unless one of them is
//! above 1, then all are on 0-100. Alpha is 0-1, a percentage, or 0-255 when above 1.
//!
//! The parser never panics, on any input. Text longer than [`MAX_INPUT`] bytes fails fast.

use std::fmt;

use anchan_core::{Color, Error};

use crate::convert::{Cmyk, Hsl, Hsv, Oklab, Oklch};
use crate::format::Format;
use crate::gamut::map_oklch;

/// The longest text, in bytes, the parser looks at.
pub const MAX_INPUT: usize = 4096;

/// A parsed color and the format it was written in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parsed {
    /// The color.
    pub color: Color,
    /// The closest copy format to what was typed, so the field can keep the user's format.
    pub format: Format,
}

/// Why a text holds no color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// The text is empty or only whitespace.
    Empty,
    /// The text is longer than [`MAX_INPUT`] bytes.
    TooLong,
    /// No color was found in the text.
    NotAColor,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::Empty => f.write_str("no color: the text is empty"),
            ParseError::TooLong => write!(f, "no color: the text is over {MAX_INPUT} bytes"),
            ParseError::NotAColor => f.write_str("no color found in the text"),
        }
    }
}

impl std::error::Error for ParseError {}

impl From<ParseError> for Error {
    fn from(e: ParseError) -> Self {
        Error::bad_params(e.to_string())
    }
}

/// Finds the color in `text`. See the module docs for what it accepts.
pub fn parse(text: &str) -> Result<Parsed, ParseError> {
    if text.len() > MAX_INPUT {
        return Err(ParseError::TooLong);
    }
    let lower = text.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return Err(ParseError::Empty);
    }
    let s = lower.as_bytes();
    let toks = tokens(s);
    function(&toks)
        .or_else(|| labelled(&toks))
        .or_else(|| prefixed_hex(s))
        .or_else(|| bare_numbers(&toks))
        // A failed `rgb(123456)` must not come back as hex from its own arguments.
        .or_else(|| (!has_call(&toks)).then(|| bare_hex(s)).flatten())
        .ok_or(ParseError::NotAColor)
}

// Tokens ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Unit {
    None,
    Percent,
    Deg,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Num {
    v: f64,
    unit: Unit,
    /// Written with a decimal point.
    dot: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok<'a> {
    Num(Num),
    /// A run of ASCII letters.
    Word(&'a [u8]),
    Open,
    Close,
    Slash,
    /// Anything else that is not a separator (space, `,`, `;`, `:`, `=`).
    Other,
}

fn is_sep(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b',' | b';' | b':' | b'=')
}

/// Splits ASCII-lowercased text into tokens. Non-ASCII bytes become `Other`, except `°`.
fn tokens(s: &[u8]) -> Vec<Tok<'_>> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&b) = s.get(i) {
        if is_sep(b) {
            i += 1;
        } else if b.is_ascii_alphabetic() {
            let end = run(s, i, |b| b.is_ascii_alphabetic());
            out.push(Tok::Word(s.get(i..end).unwrap_or_default()));
            i = end;
        } else if let Some((num, end)) = number(s, i) {
            out.push(Tok::Num(num));
            i = end;
        } else {
            out.push(match b {
                b'(' => Tok::Open,
                b')' => Tok::Close,
                b'/' => Tok::Slash,
                _ => Tok::Other,
            });
            i += 1;
        }
    }
    out
}

/// The end of the run of bytes matching `f` that starts at `start`.
fn run(s: &[u8], start: usize, f: impl Fn(u8) -> bool) -> usize {
    let mut end = start;
    while s.get(end).is_some_and(|&b| f(b)) {
        end += 1;
    }
    end
}

/// A number at `start`: `[+-]?(digits[.digits]|.digits)` and an optional unit suffix.
fn number(s: &[u8], start: usize) -> Option<(Num, usize)> {
    let mut i = start;
    if matches!(s.get(i), Some(b'+' | b'-')) {
        i += 1;
    }
    let int_end = run(s, i, |b| b.is_ascii_digit());
    let mut end = int_end;
    let mut dot = false;
    if s.get(end) == Some(&b'.') {
        let frac_end = run(s, end + 1, |b| b.is_ascii_digit());
        if frac_end > end + 1 || int_end > i {
            dot = true;
            end = frac_end;
        }
    }
    if end == i {
        return None;
    }
    // The range holds only ASCII sign, digits and a point, so it is valid UTF-8.
    let v: f64 = std::str::from_utf8(s.get(start..end)?).ok()?.parse().ok()?;
    if !v.is_finite() {
        return None;
    }
    // A second point (`0.5.5`) is a malformed number, not two numbers.
    if s.get(end) == Some(&b'.') {
        return None;
    }
    let (unit, end) = if s.get(end) == Some(&b'%') {
        (Unit::Percent, end + 1)
    } else if s.get(end..end + 3) == Some(b"deg") {
        (Unit::Deg, end + 3)
    } else if s.get(end..end + 2) == Some("°".as_bytes()) {
        (Unit::Deg, end + 2)
    } else {
        (Unit::None, end)
    };
    Some((Num { v, unit, dot }, end))
}

// Models ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Rgb,
    Hsl,
    Hsv,
    Oklch,
    Cmyk,
}

impl Kind {
    fn from_name(name: &[u8]) -> Option<Kind> {
        Some(match name {
            b"rgb" | b"rgba" => Kind::Rgb,
            b"hsl" | b"hsla" => Kind::Hsl,
            b"hsv" | b"hsva" | b"hsb" | b"hsba" => Kind::Hsv,
            b"oklch" => Kind::Oklch,
            b"cmyk" | b"cmyka" => Kind::Cmyk,
            _ => return None,
        })
    }

    fn channels(self) -> usize {
        if self == Kind::Cmyk { 4 } else { 3 }
    }
}

/// Builds a color of `kind` from its channels and an optional alpha.
fn build(kind: Kind, ch: &[Num], alpha: Option<Num>) -> Option<Parsed> {
    if ch.len() != kind.channels() {
        return None;
    }
    let a = match alpha {
        None => 1.0,
        Some(n) => alpha_value(n)?,
    };
    let (color, format) = match kind {
        Kind::Rgb => {
            let unit = ch.iter().all(|n| n.unit == Unit::Percent || n.v <= 1.0)
                && ch.iter().any(|n| n.unit == Unit::None && n.dot);
            let v = |n: Num| match n.unit {
                Unit::Percent => Some(n.v / 100.0),
                Unit::None if unit => Some(n.v),
                Unit::None => Some(n.v / 255.0),
                Unit::Deg => None,
            };
            let format = if ch.iter().any(|n| n.unit == Unit::Percent) {
                Format::RgbPercent
            } else if unit {
                Format::RgbUnit
            } else {
                Format::Rgb
            };
            let color = Color::new(v(ch[0])?, v(ch[1])?, v(ch[2])?, a).ok()?;
            (color, format)
        }
        Kind::Hsl | Kind::Hsv => {
            let h = degrees(ch[0])?;
            let [s, x] = fractions([ch[1], ch[2]])?;
            if kind == Kind::Hsl {
                (Hsl { h, s, l: x }.to_color(a).ok()?, Format::Hsl)
            } else {
                (Hsv { h, s, v: x }.to_color(a).ok()?, Format::Hsv)
            }
        }
        Kind::Cmyk => {
            let [c, m, y, k] = fractions([ch[0], ch[1], ch[2], ch[3]])?;
            (Cmyk { c, m, y, k }.to_color(a).ok()?, Format::Cmyk)
        }
        Kind::Oklch => {
            let l = match ch[0].unit {
                Unit::Percent => ch[0].v / 100.0,
                Unit::None if ch[0].v > 1.0 => ch[0].v / 100.0,
                Unit::None => ch[0].v,
                Unit::Deg => return None,
            };
            let c = match ch[1].unit {
                // CSS: 100% chroma is 0.4.
                Unit::Percent => ch[1].v * 0.004,
                Unit::None => ch[1].v,
                Unit::Deg => return None,
            };
            let h = degrees(ch[2])?;
            (oklch(Oklch { l, c, h }, a)?, Format::Oklch)
        }
    };
    Some(Parsed { color, format })
}

/// How far outside sRGB, relative to the largest linear channel, an OKLCH value may be and
/// still count as rounding. Written values have 3 decimals, which can land just outside.
const ROUNDING_SLACK: f64 = 0.01;

/// OKLCH to sRGB: clipped when only rounding puts it outside the gamut, gamut mapped
/// otherwise. Near a primary, mapping a rounded edge color lowers its chroma far more than
/// clipping moves it.
fn oklch(lch: Oklch, alpha: f64) -> Option<Color> {
    if !(lch.l.is_finite() && lch.c.is_finite() && lch.h.is_finite()) {
        return None;
    }
    let linear = Oklab::from(lch).to_linear();
    if (0.0..=1.0).contains(&lch.l) && linear.in_gamut(ROUNDING_SLACK) {
        lch.to_color(alpha).ok()
    } else {
        Some(map_oklch(lch, alpha).ok()?.color)
    }
}

fn alpha_value(n: Num) -> Option<f64> {
    match n.unit {
        Unit::Percent => Some(n.v / 100.0),
        Unit::None if n.v > 1.0 => Some(n.v / 255.0),
        Unit::None => Some(n.v),
        Unit::Deg => None,
    }
}

fn degrees(n: Num) -> Option<f64> {
    (n.unit != Unit::Percent).then_some(n.v)
}

/// 0-1 channels: each `%` value is divided by 100, and the rest are too when one is above 1.
fn fractions<const N: usize>(ch: [Num; N]) -> Option<[f64; N]> {
    if ch.iter().any(|n| n.unit == Unit::Deg) {
        return None;
    }
    let hundred = ch.iter().any(|n| n.unit == Unit::None && n.v > 1.0);
    Some(ch.map(|n| {
        if n.unit == Unit::Percent || hundred {
            n.v / 100.0
        } else {
            n.v
        }
    }))
}

/// Channels then an optional alpha, from the numbers of a function or list. A `/` may stand
/// before the alpha.
fn split(kind: Kind, toks: &[Tok<'_>]) -> Option<Parsed> {
    let mut nums = Vec::new();
    let mut slash_at = None;
    for t in toks {
        match t {
            Tok::Num(n) => nums.push(*n),
            Tok::Slash if slash_at.is_none() => slash_at = Some(nums.len()),
            _ => return None,
        }
    }
    let n = kind.channels();
    if slash_at.is_some_and(|at| at != n) {
        return None;
    }
    match nums.len() {
        len if len == n => build(kind, &nums, None),
        len if len == n + 1 => build(kind, nums.get(..n)?, nums.get(n).copied()),
        _ => None,
    }
}

// Strategies -----------------------------------------------------------------------------

/// `name(args)` anywhere in the text. A missing `)` is fine.
fn function(toks: &[Tok<'_>]) -> Option<Parsed> {
    toks.iter().enumerate().find_map(|(i, t)| {
        let Tok::Word(name) = t else { return None };
        let kind = Kind::from_name(name)?;
        if toks.get(i + 1) != Some(&Tok::Open) {
            return None;
        }
        let args = toks.get(i + 2..)?;
        let end = args
            .iter()
            .position(|t| *t == Tok::Close)
            .unwrap_or(args.len());
        split(kind, args.get(..end)?)
    })
}

/// True when the text holds a color function name followed by `(`.
fn has_call(toks: &[Tok<'_>]) -> bool {
    toks.windows(2)
        .any(|w| matches!(w, [Tok::Word(name), Tok::Open] if Kind::from_name(name).is_some()))
}

/// The channel a label names. `b` is blue or brightness, and `c` cyan or chroma, depending on
/// the other labels.
fn label(word: &[u8]) -> Option<u8> {
    Some(match word {
        b"r" | b"red" => b'r',
        b"g" | b"green" => b'g',
        b"b" | b"blue" => b'b',
        b"h" | b"hue" => b'h',
        b"s" | b"sat" | b"saturation" => b's',
        b"l" | b"light" | b"lightness" => b'l',
        b"v" | b"val" | b"value" | b"bri" | b"brightness" => b'v',
        b"c" | b"cyan" | b"chroma" => b'c',
        b"m" | b"magenta" => b'm',
        b"y" | b"yellow" => b'y',
        b"k" | b"black" | b"key" => b'k',
        b"a" | b"alpha" | b"opacity" => b'a',
        _ => return None,
    })
}

/// The label sets [`labelled`] tries, in order; the first whose labels are all present wins.
/// In `hsb`, `b` is brightness.
const LABEL_SETS: [(&[u8], Kind); 6] = [
    (b"cmyk", Kind::Cmyk),
    (b"rgb", Kind::Rgb),
    (b"hsl", Kind::Hsl),
    (b"hsv", Kind::Hsv),
    (b"hsb", Kind::Hsv),
    (b"lch", Kind::Oklch),
];

/// `label value` pairs, such as `r: 255 g: 128 b: 0`. Each label counts once.
fn labelled(toks: &[Tok<'_>]) -> Option<Parsed> {
    let mut found: Vec<(u8, Num)> = Vec::new();
    for pair in toks.windows(2) {
        if let [Tok::Word(w), Tok::Num(n)] = pair
            && let Some(l) = label(w)
            && !found.iter().any(|(k, _)| *k == l)
        {
            found.push((l, *n));
        }
    }
    let get = |l: u8| found.iter().find(|(k, _)| *k == l).map(|(_, n)| *n);
    let pick = |ls: &[u8]| ls.iter().map(|l| get(*l)).collect::<Option<Vec<Num>>>();
    let (kind, ch) = LABEL_SETS
        .iter()
        .find_map(|&(labels, kind)| Some((kind, pick(labels)?)))?;
    build(kind, &ch, get(b'a'))
}

/// The color a run of 3, 4, 6 or 8 hex digits spells (no prefix). Anything else is `None`.
/// The palette readers and the color-name table share it.
pub(crate) fn hex_digits(digits: &[u8]) -> Option<Color> {
    let d = |i: usize| digits.get(i).and_then(|&b| char::from(b).to_digit(16));
    let byte = |i: usize| u8::try_from(d(i)? * 16 + d(i + 1)?).ok();
    let short = |i: usize| u8::try_from(d(i)? * 17).ok();
    let [r, g, b, a] = match digits.len() {
        3 => [short(0)?, short(1)?, short(2)?, 255],
        4 => [short(0)?, short(1)?, short(2)?, short(3)?],
        6 => [byte(0)?, byte(2)?, byte(4)?, 255],
        8 => [byte(0)?, byte(2)?, byte(4)?, byte(6)?],
        _ => return None,
    };
    Some(Color::from_rgba8(r, g, b, a))
}

/// [`hex_digits`] as a parse result.
fn hex(digits: &[u8]) -> Option<Parsed> {
    Some(Parsed {
        color: hex_digits(digits)?,
        format: Format::Hex,
    })
}

/// True when the byte at `i` ends a hex run: the end of the text, or not a letter or digit.
fn boundary(s: &[u8], i: usize) -> bool {
    !s.get(i).is_some_and(|b| b.is_ascii_alphanumeric())
}

/// `#rrggbb` or `0xrrggbb` anywhere. `0x` must start a word.
fn prefixed_hex(s: &[u8]) -> Option<Parsed> {
    (0..s.len()).find_map(|i| {
        let start = if s.get(i) == Some(&b'#') {
            i + 1
        } else if s.get(i..i + 2) == Some(b"0x") && (i == 0 || boundary(s, i - 1)) {
            i + 2
        } else {
            return None;
        };
        let end = run(s, start, |b| b.is_ascii_hexdigit());
        if !boundary(s, end) {
            return None;
        }
        hex(s.get(start..end)?)
    })
}

/// A bare list of numbers: 3 or 4 is RGB, unless the first is in degrees, then HSL.
fn bare_numbers(toks: &[Tok<'_>]) -> Option<Parsed> {
    let hsl = matches!(toks.first(), Some(Tok::Num(n)) if n.unit == Unit::Deg);
    split(if hsl { Kind::Hsl } else { Kind::Rgb }, toks)
}

/// 6 or 8 hex digits standing alone anywhere, or 3 or 4 as the whole text.
fn bare_hex(s: &[u8]) -> Option<Parsed> {
    if s.iter().all(|b| b.is_ascii_hexdigit()) && matches!(s.len(), 3 | 4) {
        return hex(s);
    }
    let mut i = 0;
    while i < s.len() {
        if s.get(i).is_some_and(|b| b.is_ascii_hexdigit()) && (i == 0 || boundary(s, i - 1)) {
            let end = run(s, i, |b| b.is_ascii_hexdigit());
            if boundary(s, end)
                && matches!(end - i, 6 | 8)
                && let Some(p) = hex(s.get(i..end)?)
            {
                return Some(p);
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_take_units_and_points() {
        let n = |t: &str| number(t.as_bytes(), 0).map(|(n, end)| (n.v, n.unit, n.dot, end));
        assert_eq!(n("50%"), Some((50.0, Unit::Percent, false, 3)));
        assert_eq!(n("-.5deg"), Some((-0.5, Unit::Deg, true, 6)));
        assert_eq!(n("1."), Some((1.0, Unit::None, true, 2)));
        assert_eq!(n("30°"), Some((30.0, Unit::Deg, false, 4)));
        assert_eq!(n("."), None);
        assert_eq!(n("0.5.5"), None);
        assert_eq!(n("1.."), None);
        assert_eq!(n("-"), None);
        assert_eq!(n(&"9".repeat(400)), None);
    }
}
