//! Adobe Swatch Exchange (`.ase`).
//!
//! A big-endian binary file: the `ASEF` signature, version 1.0, a block count, then blocks.
//! Each block is a `u16` type and a `u32` length, then its body:
//!
//! - group start (`0xC001`): a name;
//! - group end (`0xC002`): nothing;
//! - color (`0x0001`): a name, a four-byte model (`RGB `, `CMYK`, `LAB ` or `Gray`), its
//!   `f32` channels (3, 4, 3 or 1), and a `u16` kind (global, spot or normal).
//!
//! A name is a `u16` count of UTF-16 code units, the last of which is a terminating zero.
//!
//! Shade palettes are flat. The reader takes every color in file order, groups or not, and
//! names the palette after the group when the file has exactly one. The writer wraps the
//! colors in one group named after the palette (none when the name is empty) and writes each
//! as an RGB normal color. ASE has no alpha, so it is dropped.
//!
//! Lab is CIE Lab under D50, as Adobe uses, converted to sRGB with Bradford adaptation. L is
//! read as 0-1, or 0-100 when above 1, since writers differ. Gray is 0 for black and 1 for
//! white. CMYK uses the naive device formula, like [`crate::Cmyk`].

use super::{MAX_COLORS, MAX_NAME_CHARS, Palette, PaletteEntry, PaletteError, PaletteFormat};
use crate::convert::{Cmyk, LinearRgb};
use shade_core::Color;

/// The first four bytes of every `.ase` file.
pub(super) const SIGNATURE: &[u8] = b"ASEF";

const FORMAT: PaletteFormat = PaletteFormat::Ase;
const GROUP_START: u16 = 0xC001;
const GROUP_END: u16 = 0xC002;
const COLOR: u16 = 0x0001;
/// The color kind written: a normal (process, non-global) color.
const KIND_NORMAL: u16 = 2;
/// The most UTF-16 code units a name may declare. A `u16` count allows 65535; nothing real
/// comes close, and the cap keeps a hostile count from asking for a large buffer.
const MAX_NAME_UNITS: usize = 4 * MAX_NAME_CHARS + 1;

/// A cursor over the input that fails instead of reading past the end.
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    /// Where `bytes` starts in the file, for error messages.
    base: usize,
}

impl<'a> Reader<'a> {
    fn err(&self, reason: impl Into<String>) -> PaletteError {
        PaletteError::invalid(FORMAT, format!("byte {}", self.base + self.pos), reason)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], PaletteError> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.bytes.len());
        let Some(slice) = end.and_then(|e| self.bytes.get(self.pos..e)) else {
            return Err(self.err("the file ends early"));
        };
        self.pos += n;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], PaletteError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u16(&mut self) -> Result<u16, PaletteError> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32, PaletteError> {
        Ok(u32::from_be_bytes(self.array()?))
    }

    fn f32(&mut self) -> Result<f64, PaletteError> {
        let v = f64::from(f32::from_be_bytes(self.array()?));
        if v.is_finite() {
            Ok(v)
        } else {
            Err(self.err("a channel is not a finite number"))
        }
    }

    fn name(&mut self) -> Result<String, PaletteError> {
        let units = usize::from(self.u16()?);
        if units > MAX_NAME_UNITS {
            return Err(self.err(format!("a name is over {MAX_NAME_UNITS} characters")));
        }
        let mut code = Vec::with_capacity(units);
        for _ in 0..units {
            code.push(self.u16()?);
        }
        // The terminating zero is optional in practice; stop at the first one.
        let end = code.iter().position(|&u| u == 0).unwrap_or(code.len());
        Ok(String::from_utf16_lossy(
            code.get(..end).unwrap_or_default(),
        ))
    }
}

pub(super) fn read(bytes: &[u8]) -> Result<Palette, PaletteError> {
    let mut r = Reader {
        bytes,
        pos: 0,
        base: 0,
    };
    if r.take(4)? != SIGNATURE {
        return Err(PaletteError::invalid(
            FORMAT,
            "byte 0",
            "missing the ASEF signature",
        ));
    }
    let major = r.u16()?;
    let _minor = r.u16()?;
    if major != 1 {
        return Err(r.err(format!("version {major} is not supported")));
    }
    let blocks = r.u32()?;
    let mut palette = Palette::default();
    let mut groups = Vec::new();
    for _ in 0..blocks {
        // Some writers count blocks loosely; a clean end of file is the end of the list.
        if r.pos == bytes.len() {
            break;
        }
        let kind = r.u16()?;
        let len = usize::try_from(r.u32()?).map_err(|_| r.err("a block is too long"))?;
        let start = r.pos;
        // Each body is read on its own, so a bad length inside it cannot reach the next block.
        let mut b = Reader {
            bytes: r.take(len)?,
            pos: 0,
            base: start,
        };
        match kind {
            GROUP_START => groups.push(b.name()?),
            GROUP_END => {}
            COLOR => {
                if palette.colors.len() >= MAX_COLORS {
                    return Err(PaletteError::TooManyColors);
                }
                let name = b.name()?;
                let color = color(&mut b)?;
                palette.colors.push(PaletteEntry::new(name, color));
            }
            // Unknown block types are skipped by their length.
            _ => {}
        }
    }
    if let [only] = groups.as_slice() {
        palette.name = only.clone();
    }
    Ok(palette)
}

/// A color body after its name: the model, its channels and the kind.
fn color(r: &mut Reader<'_>) -> Result<Color, PaletteError> {
    let model = r.array::<4>()?;
    let color = match &model {
        b"RGB " => {
            let (red, g, b) = (r.f32()?, r.f32()?, r.f32()?);
            Color::rgb(red, g, b).ok()
        }
        b"CMYK" => {
            let (c, m, y, k) = (r.f32()?, r.f32()?, r.f32()?, r.f32()?);
            let clamp = |v: f64| v.clamp(0.0, 1.0);
            Cmyk {
                c: clamp(c),
                m: clamp(m),
                y: clamp(y),
                k: clamp(k),
            }
            .to_color(1.0)
            .ok()
        }
        b"LAB " => {
            let (l, a, b) = (r.f32()?, r.f32()?, r.f32()?);
            lab_d50(if l > 1.0 { l } else { l * 100.0 }, a, b)
        }
        b"Gray" => {
            let v = r.f32()?;
            Color::rgb(v, v, v).ok()
        }
        other => {
            let shown = String::from_utf8_lossy(other).into_owned();
            return Err(r.err(format!("color model {shown:?} is not supported")));
        }
    };
    let _kind = r.u16()?;
    color.ok_or_else(|| r.err("a color is not a finite number"))
}

/// CIE Lab (D50) to sRGB, through XYZ and a Bradford-adapted matrix.
fn lab_d50(l: f64, a: f64, b: f64) -> Option<Color> {
    const EPSILON: f64 = 216.0 / 24389.0;
    const KAPPA: f64 = 24389.0 / 27.0;
    const WHITE: [f64; 3] = [0.964_22, 1.0, 0.825_21];
    let fy = (l + 16.0) / 116.0;
    let fx = fy + a / 500.0;
    let fz = fy - b / 200.0;
    let inv = |t: f64| {
        let t3 = t * t * t;
        if t3 > EPSILON {
            t3
        } else {
            (116.0 * t - 16.0) / KAPPA
        }
    };
    let y = if l > KAPPA * EPSILON {
        fy * fy * fy
    } else {
        l / KAPPA
    };
    let (x, z) = (inv(fx) * WHITE[0], inv(fz) * WHITE[2]);
    let lin = LinearRgb {
        r: 3.133_856_1 * x - 1.616_866_7 * y - 0.490_614_6 * z,
        g: -0.978_768_4 * x + 1.916_141_5 * y + 0.033_454_0 * z,
        b: 0.071_945_3 * x - 0.228_991_4 * y + 1.405_242_7 * z,
    };
    let clamp = |v: f64| v.clamp(0.0, 1.0);
    LinearRgb {
        r: clamp(lin.r),
        g: clamp(lin.g),
        b: clamp(lin.b),
    }
    .to_color(1.0)
    .ok()
}

pub(super) fn write(palette: &Palette) -> Vec<u8> {
    let grouped = !palette.name.is_empty();
    let blocks = palette.colors.len() + if grouped { 2 } else { 0 };
    let mut out = Vec::new();
    out.extend_from_slice(SIGNATURE);
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&u32::try_from(blocks).unwrap_or(u32::MAX).to_be_bytes());
    if grouped {
        block(&mut out, GROUP_START, &name_bytes(&palette.name));
    }
    for entry in &palette.colors {
        let mut body = name_bytes(&entry.name);
        body.extend_from_slice(b"RGB ");
        for v in [entry.color.r(), entry.color.g(), entry.color.b()] {
            // Channels are in 0..=1, so the narrowing only rounds.
            #[allow(clippy::cast_possible_truncation)]
            body.extend_from_slice(&(v as f32).to_be_bytes());
        }
        body.extend_from_slice(&KIND_NORMAL.to_be_bytes());
        block(&mut out, COLOR, &body);
    }
    if grouped {
        block(&mut out, GROUP_END, &[]);
    }
    out
}

fn block(out: &mut Vec<u8>, kind: u16, body: &[u8]) {
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(body);
}

/// A name as a UTF-16 unit count (terminator included), the units, and the zero. Names are
/// cut to fit the reader's cap.
fn name_bytes(name: &str) -> Vec<u8> {
    let mut units: Vec<u16> = name.encode_utf16().filter(|&u| u != 0).collect();
    units.truncate(MAX_NAME_UNITS - 1);
    // Never end on half a surrogate pair.
    if units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
        units.pop();
    }
    units.push(0);
    let mut out = Vec::with_capacity(2 + units.len() * 2);
    out.extend_from_slice(&u16::try_from(units.len()).unwrap_or(u16::MAX).to_be_bytes());
    for u in units {
        out.extend_from_slice(&u.to_be_bytes());
    }
    out
}
