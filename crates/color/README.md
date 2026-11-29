# shade-color

Color conversions, parsing, formatting, names, contrast and palette file formats. Colors are
stored as `shade_core::Color` (f64 sRGB plus straight alpha) and converted on demand.

| Module | What it holds |
|---|---|
| `convert` | `LinearRgb`, `Hsl`, `Hsv`, `Cmyk`, `Oklab` and `Oklch`: `From<Color>` and `to_color(alpha)` for each. |
| `edit` | `Model`, its `Channel` ranges, and `ModelColor`: a color held as one model's own values. |
| `gamut` | `map_oklch`: OKLCH to sRGB by lowering chroma, with an in-gamut flag. |
| `names` | The embedded name list and `nearest`, the closest name in OKLab. |
| `tints` | `tints_and_shades`: N steps of OKLCH lightness through a color, lightest first. |
| `harmony` | `Harmony` (complement, analogous, triadic, split) and its colors. |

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
  to the largest in-gamut chroma below the input, and `in_gamut()` reports false. The search
  finds every gamut edge along the chroma ray, since on a primary's hue the gamut leaves the
  ray and touches back at the primary. Plain `Oklch::to_color` clips instead.
- The in-gamut slack is 1e-10 of the largest linear channel, so it only absorbs rounding,
  even near black.
- The OKLab matrices are the full-precision ones from CSS Color 4, with exact inverses
  computed at compile time. The sRGB transfer curve uses the knee where its two pieces meet
  (0.0404482...) rather than the rounded 0.04045, so it is continuous both ways.
- CMYK is the naive device formula, with no ICC profile.
- Color names come from the "best of" list of `color-name-list` 14.86.0 (MIT, see
  `ATTRIBUTION.md`): 5000 names with distinct colors in `data/color-names.csv` (100 KB),
  parsed once on first use. `nearest` is a linear scan by squared OKLab distance, alpha
  ignored, with ties going to the earlier entry.
- Tints and shades keep the input color unchanged in the middle (`steps / 2` tints above it,
  the rest as shades below) and space OKLCH lightness evenly toward white and toward black,
  leaving white and black out. Hue and chroma are kept and each step is gamut mapped, so
  only chroma drops near the ends. The Pick editor uses 11 steps; more than 256 fails.
- Harmonies turn the hue on the OKLCH wheel and keep lightness and chroma, gamut mapping any
  color that no longer fits. Offsets: complement 0/180, analogous 0/-30/+30, triadic
  0/120/240, split 0/150/210. The first color is always the input, unchanged. A gray's
  harmonies are all the input gray, unchanged.

Test it alone with `cargo test -p shade-color`. `SHADE_FULL_TESTS=1` runs the property tests
with 1024 cases.
