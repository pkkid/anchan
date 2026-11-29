# shade-color

Color conversions, parsing, formatting, names, contrast and palette file formats. Colors are
stored as `shade_core::Color` (f64 sRGB plus straight alpha) and converted on demand.

| Module | What it holds |
|---|---|
| `convert` | `LinearRgb`, `Hsl`, `Hsv`, `Cmyk`, `Oklab` and `Oklch`: `From<Color>` and `to_color(alpha)` for each. |
| `edit` | `Model`, its `Channel` ranges, and `ModelColor`: a color held as one model's own values. |
| `gamut` | `map_oklch`: OKLCH to sRGB by lowering chroma, with an in-gamut flag. |

## Rules

- All math is f64. Every model round-trips through sRGB within 1e-9.
- Hue is in degrees, `0.0..360.0`; every other channel is `0.0..=1.0` except OKLab `a`/`b`
  (`-0.4..=0.4`) and OKLCH chroma (`0.0..=0.4` as a slider range). A color with no hue converts
  to hue `0`.
- Converting back to sRGB clamps each channel and fails only on NaN, like `Color::new`.
- `ModelColor` stores the model's values, not the sRGB result. Editing one channel leaves the
  others bit for bit, so hue survives zero saturation and black, and edits never drift.
  Switching between HSL and HSV keeps the hue.
- OKLab and OKLCH values outside sRGB are gamut mapped: lightness and hue stay, chroma drops
  to the gamut edge, and `in_gamut()` reports false. Plain `Oklch::to_color` clips instead.
- The OKLab matrices are the full-precision ones from CSS Color 4, with exact inverses
  computed at compile time. The sRGB transfer curve uses the knee where its two pieces meet
  (0.0404482...) rather than the rounded 0.04045, so it is continuous both ways.
- CMYK is the naive device formula, with no ICC profile.

Test it alone with `cargo test -p shade-color`. `SHADE_FULL_TESTS=1` runs the property tests
with 1024 cases.
