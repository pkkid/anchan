# anchan-color

Color conversions, parsing, formatting, names, contrast and palette file formats. Colors are
stored as `anchan_core::Color` (f64 sRGB plus straight alpha) and converted on demand.

| Module | What it holds |
|---|---|
| `convert` | `LinearRgb`, `Hsl`, `Hsv`, `Cmyk`, `Oklab` and `Oklch`: `From<Color>` and `to_color(alpha)` for each. |
| `edit` | `Model`, its `Channel` ranges, and `ModelColor`: a color held as one model's own values. |
| `gamut` | `map_oklch`: OKLCH to sRGB by lowering chroma, with an in-gamut flag. |
| `names` | The embedded name list less its deny-list, and `nearest`, the closest kept name in OKLab. |
| `tints` | `tints_and_shades`: N steps of OKLCH lightness through a color, lightest first. |
| `harmony` | `Harmony` (complement, analogous, triadic, split) and its colors. |
| `parse` | `parse`: the lenient parser that finds a color in pasted text, and `ParseError`. |
| `format` | `Format`, the copy-format registry (stable id, label, live example), and `Format::write`. |
| `palette` | `Palette` and `PaletteEntry` (the data model), `PaletteFormat` (the file-format ids), and `palette::read` / `palette::write` on bytes. |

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
- Names are filtered by a deny-list (M2.5, #61): `data/color-names-deny.txt` lists 191 exact
  names (bands and songs, real people, brands, games, films and their characters, and slang,
  sexual, drug, political or religious names). They are dropped while the table is built, so
  `names()` holds the other 4809 and `nearest` returns the next closest kept name. A test
  fails if a deny-list line is not in the CSV, so a typo cannot keep a name. To show the whole
  upstream list, leave only comments in the file; to switch to a plainer list, replace the
  CSV and empty the deny-list.
- Tints and shades keep the input color unchanged in the middle (`steps / 2` tints above it,
  the rest as shades below) and space OKLCH lightness evenly toward white and toward black,
  leaving white and black out. Hue and chroma are kept and each step is gamut mapped, so
  only chroma drops near the ends. The Pick editor uses 11 steps; more than 256 fails.
- Harmonies turn the hue on the OKLCH wheel and keep lightness and chroma, gamut mapping any
  color that no longer fits. Offsets: complement 0/180, analogous 0/-30/+30, triadic
  0/120/240, split 0/150/210. The first color is always the input, unchanged. A gray's
  harmonies are all the input gray, unchanged.

## Formats

Every format adds alpha on its own when the color is not opaque at the format's precision
(8-bit for hex, 3 decimals elsewhere). The ids are stable: `pick.format`, starred formats and
scripts name formats by them, and `Format` serializes as its id.

| Id | Label | Opaque | With alpha |
|---|---|---|---|
| `hex` | HEX | `#3584E4` | `#3584E480` |
| `rgb` | RGB | `rgb(53, 132, 228)` | `rgba(53, 132, 228, 0.502)` |
| `rgb_percent` | RGB % | `rgb(20.8%, 51.8%, 89.4%)` | `rgba(20.8%, 51.8%, 89.4%, 0.502)` |
| `rgb_unit` | RGB 0-1 | `0.208, 0.518, 0.894` | `0.208, 0.518, 0.894, 0.502` |
| `hsl` | HSL | `hsl(213, 76%, 55%)` | `hsla(213, 76%, 55%, 0.502)` |
| `hsv` | HSV | `hsv(213, 77%, 89%)` | `hsva(213, 77%, 89%, 0.502)` |
| `oklch` | OKLCH | `oklch(61.4% 0.164 255.3)` | `oklch(61.4% 0.164 255.3 / 0.502)` |
| `cmyk` | CMYK | `cmyk(77%, 42%, 0%, 11%)` | `cmyka(77%, 42%, 0%, 11%, 0.502)` |

`format::list(color)` returns every entry in this order with the color as its example, for
`pick.format.list` and the live-value menus.

- Hex is upper case, as in the mockups. A hue that rounds to 360 is written as 0.
- `rgb_unit` keeps 3 fixed decimals, so the point tells the parser it is the 0-1 scale.

## Parsing

`parse(text)` returns the color and the format it was read as, so the text field can keep the
user's format. It tries, in order, and takes the first that works:

1. a function anywhere: `rgb`, `rgba`, `hsl`, `hsla`, `hsv`, `hsva`, `hsb`, `hsba`, `oklch`,
   `cmyk`, `cmyka`, with commas, spaces or a `/` before alpha, and a missing `)` forgiven;
2. labelled channels: `r: 255 g: 128 b: 0`, `red=1.0 green=0.5 blue=0`, `h 30 s 100% l 50%`,
   `c m y k`, and `a`/`alpha`/`opacity`. `b` is brightness next to `h` and `s`, and `c` is
   chroma next to `l` and `h`;
3. hex with a `#` or `0x` prefix anywhere (3, 4, 6 or 8 digits);
4. a bare list of 3 or 4 numbers, read as RGB, or as HSL when the first is in degrees;
5. bare hex: 6 or 8 digits standing alone anywhere, or 3 or 4 digits as the whole text
   (short bare hex inside other text is too often a word or a year). Skipped when the text
   holds a color function, so a malformed `rgb(123456)` is an error rather than `#123456`.

Scales:

- Numbers take `%` and `deg`/`°`. Case does not matter. A number with two points
  (`0.5.5`) is malformed, not two numbers.
- RGB channels without `%` are 0-1 when every one is at most 1 and one has a decimal point
  (`rgb(1.0, 0.5, 0)`), and 0-255 otherwise (`rgb(1, 1, 1)` is nearly black).
- Saturation, lightness, value and CMYK channels without `%` are 0-1, unless one is above 1,
  then all of them are 0-100.
- Alpha is 0-1, a percentage, or 0-255 when above 1.
- OKLCH lightness is a percentage, 0-1, or 0-100 when above 1. Chroma takes `%` as in CSS
  (100% is 0.4). A value that only rounding puts outside sRGB (within 1% of the largest
  linear channel) is clipped; anything further out is gamut mapped with `map_oklch`. Mapping a
  rounded edge color would cost it real chroma near the primaries.
- Out-of-range channels clamp, as in `Color::new`.

Text over `MAX_INPUT` (4096) bytes fails with `TooLong`, blank text with `Empty`, and
anything else without a color with `NotAColor`. `ParseError` converts to a `bad_params`
`anchan_core::Error`. The parser never panics; the property tests feed it arbitrary,
non-ASCII and oversized strings.

## Palettes

`Palette` is pure data: a `name`, an ordered `colors` list of `PaletteEntry` (`name` and
`color`), and on both an `extra` map of JSON fields Anchan does not know, kept through a load
and save. Its own serde form is a plain JSON value that embeds in a larger document (the
config store keeps palettes that way), unknown fields included; Anchan JSON is that value plus
a `version`. The engine owns the store, palette ids and the
active palette; this crate never touches files (`color` sits below `fs`), so the store reads
the bytes and hands them to `palette::read`, and writes what `palette::write` returns.

The format ids are stable: `palette.import` and `palette.export` take them as `format`, and
`PaletteFormat` serializes as its id.

| Id | Extension | Read | Write | Keeps |
|---|---|---|---|---|
| `gpl` | `.gpl` | yes | yes | names, 8-bit RGB (alpha dropped) |
| `ase` | `.ase` | yes | yes | names, f32 RGB (alpha dropped) |
| `json` | `.json` | yes | yes | everything, f64 colors, unknown fields |
| `css` | `.css` | no | yes | names as `--var` names, hex |
| `scss` | `.scss` | no | yes | names as `$var` names, hex |
| `hex` | `.txt`, `.hex` | yes | yes | 8-bit RGBA (names read, not written) |

`PaletteFormat::from_extension` maps a file extension to a format and `PaletteFormat::sniff`
guesses a readable one from the bytes (`ASEF`, a `GIMP Palette` header, a `{`, else a hex
list), for an import without `format`.

- **Writers are deterministic**: the same palette always gives the same bytes, and reading
  then writing a `.gpl` gives back the same bytes. The M1 acceptance test compares an exported
  `.gpl` against a golden file.
- **`.gpl`** is written as GIMP does: `GIMP Palette`, `Name:`, `Columns: 0`, `#`, then
  `%3d %3d %3d`, a tab and the name, with `\n` line ends. Control characters in names become
  spaces. The reader skips a BOM, comments, blank lines and unknown `Key:` lines, accepts CRLF,
  reads non-UTF-8 names lossily, and reads `Channels: RGBA` files with a fourth alpha number.
- **`.ase`** is written as one group named after the palette (no group when the name is
  empty) holding RGB normal colors. The reader flattens groups in file order, takes the name of
  the group when there is exactly one, skips unknown block types by their length, and reads RGB,
  CMYK (naive), Gray (0 black, 1 white) and Lab (D50, Bradford adapted to sRGB; L as 0-1, or
  0-100 when above 1). Each block body is read on its own, so a bad length inside one cannot
  run into the next.
- **Anchan JSON** is `{"version": 1, "name", "colors": [{"name", "color": {r, g, b, a}}]}`,
  pretty-printed with known fields first, unknown ones after in sorted order, and a final
  newline. f64 colors round-trip exactly (`serde_json`'s `float_roundtrip`). A missing
  `version` reads as 1; a newer one fails rather than guess.
- **CSS and SCSS** name each variable from its color: lower case ASCII letters and digits,
  other runs become `-`, an empty result is `color-<n>`, a leading digit gets `color-`, and
  repeats get `-2`, `-3`. Values are hex with alpha when not opaque. The palette name is a
  comment at the top.
- **Hex lists** are written as one `#RRGGBB` or `#RRGGBBAA` per line, nothing else. The reader
  takes 3, 4, 6 or 8 digits with `#`, `0x` or nothing, several per line split by spaces,
  commas or semicolons, or one color then a name; `//` and `;` start comment lines.

Caps, all public constants in `palette`: input over `MAX_BYTES` (16 MiB) fails with
`TooLarge`, more than `MAX_COLORS` (10,000) colors fails with `TooManyColors` on read and
write, names are cut to `MAX_NAME_CHARS` (256) characters, and an `.ase` name may declare at
most `4 * MAX_NAME_CHARS + 1` UTF-16 units. Errors are `PaletteError`, which says the format and
where (a line, byte offset or JSON position) and converts to a `bad_params` error. The `.ase`
and `.gpl` readers are fuzzed with random bytes and with valid files mutated a few bytes at a
time; every reader takes random text.

Test it alone with `cargo test -p anchan-color`. `ANCHAN_FULL_TESTS=1` runs the property tests
with 256 cases, and `ANCHAN_DEEP_TESTS=1` with 1024.
