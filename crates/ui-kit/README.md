# anchan-ui-kit

egui tokens and widgets (Adwaita, Fluent and macOS token sets; only the Adwaita set exists so
far). Every widget reads its colors and metrics from `Tokens`, names itself for AccessKit and
only reports what the user did; the caller sends the command.

| Module | What it holds |
|---|---|
| `tokens` | `Tokens` (every token of docs/ux-guidelines.md §4, dark and light, accent as an input) and `apply`, which maps them onto egui's `Style` and installs the fonts |
| `fonts` | the bundled Adwaita Sans and Adwaita Mono as egui families (the files live in `anchan_render::fonts`, OFL-1.1, see `crates/render/assets/fonts/OFL.txt`), and the Material Symbols Rounded icon subset in `assets/icons` (Apache-2.0) |
| `testing` | the headless harness (`TestUi`, rendering over the window background or any color, such as transparent), the CPU rasterizer (`testing::raster`) and `assert_snapshot!` |
| `widgets` | the widgets below, and helpers they share (focus ring, flat overlay, on-fill color) |

| Widget module | What it holds |
|---|---|
| `button` | `Button` (flat, raised, accent, destructive; label, icon or both, with a tooltip) and the `Icon` set |
| `segmented` | `Segmented`, the segmented control; `icons` shows icons in place of the labels (which stay the names and tooltips) |
| `headerbar` | `HeaderBar` with GNOME's `ButtonLayout` |
| `card` | `Card` of `Row`s (libadwaita's boxed list) |
| `entry`, `switch` | `Entry` and `Switch` |
| `menu` | popover `Menu`s (`popover`, `menu::context`) and `Dropdown` |
| `toast` | `Toasts`, one at a time with Undo, fading out |
| `dialog` | `AlertDialog`, whose default response is always safe |
| `prefs` | `PrefsDialog` with pages, `Group`, and `PrefRow` with a switch, spin, combo, slider or color control, plus `SpinEntry`, `Slider` and their `Number` range |
| `color_button` | `ColorButton`, a swatch opening a popover of palette colors and a hex entry |
| `slider` | `ColorSlider`, one channel of a color in any model |
| `swatch` | `Swatch`, `SwatchStrip` and `SwatchGrid`, with color drag and drop |
| `pill` | `ValuePill`, `HintBar` and `OsdPill` |
| `checker` | the checkerboard under translucent colors, cached textures, and the neutral `paper` and `ink` |
| `window` | the top-level window's rounded shape and outline, and its resize band, which reports a `ResizeDirection` for `BeginResize` |

`widgets` also re-exports `Model` and `ModelColor`, the color types the slider takes.

Test it alone with `cargo test -p anchan-ui-kit`. The integration tests live in `tests/ui-kit/`,
one module per area with shared helpers in `support.rs`. Snapshot baselines live in
`tests/ui-kit/snapshots/`; rewrite them with `ANCHAN_UPDATE_SNAPSHOTS=1` (docs/development.md).
