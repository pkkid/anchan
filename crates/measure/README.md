# anchan-measure

Ruler math: tick layout, scale factors and snapping on images. Everything is a pure function
of a checked `Ruler`, and all output is in ruler-local physical pixels (origin at the top-left
corner).

| Module | What it holds |
|---|---|
| `lib` | `Orientation` and `Ruler`: orientation, length and thickness in logical px, the `ScaleFactor`, physical sizes, and `snap` from a logical value to its physical pixel. |
| `ticks` | `layout`: the ticks on both long edges (short every 2 px, medium every 10, long every 50) and the labels every 100 px, with their boxes for a font size. |
| `readout` | `readout`: the pointer's value, its line across the ruler, and the value box that flips before the line near the far end. |

## Rules

- The ruler counts logical pixels. Marks are placed on the physical pixel holding their
  logical position, one `line_width` (the scale rounded down, at least 1) wide, so they stay
  sharp at 1x, 1.5x and 2x.
- Lengths outside `20..=16384`, thicknesses outside `16..=200`, font sizes outside `6..=72`
  and NaN or infinite pointers are refused with `ValueError`; nothing here panics. A finite
  pointer past either end reads that end.
- Label and readout boxes are sized from the font size with a fixed digit advance (0.6 em),
  since the ruler font uses tabular digits. Labels that would cross an end are left out.

Test it alone with `cargo test -p anchan-measure`.
