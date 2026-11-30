# shade-ui-kit

egui tokens and widgets (Adwaita, Fluent and macOS token sets).

| Module | What it holds |
|---|---|
| `tokens` | `Tokens` (every token of docs/ux-guidelines.md §4, dark and light, accent as an input) and `apply`, which maps them onto egui's `Style` |
| `fonts` | the bundled Adwaita Sans and Adwaita Mono as egui families (the files live in `shade_render::fonts`, OFL-1.1, see `crates/render/assets/fonts/OFL.txt`), and the Material Symbols Rounded icon subset in `assets/icons` (Apache-2.0) |
| `testing` | the headless harness (`TestUi`, rendering over the window background or any color, such as transparent), the CPU rasterizer (`testing::raster`) and `assert_snapshot!` |
| `widgets` | `slider` (the color slider), `swatch` (swatch, strip and grid, with color drag and drop), `pill` (value pill, hint bar, OSD pill), `checker` (checkerboard, cached textures, neutral paper and ink); and the chrome widgets, each reading its colors and metrics from `Tokens` and naming itself for AccessKit: `Button` (flat, raised, accent, destructive, icon with tooltip) and `Icon`, `Segmented`, `HeaderBar` with GNOME's `ButtonLayout`, `Card` of rows, `Entry`, `Switch`, popover `Menu` and `Dropdown`, `Toasts`, `AlertDialog` (the default response is always safe); `prefs` (the preferences dialog: `PrefsDialog` with pages, `Group`, and `PrefRow` with a switch, spin, combo, slider or color control, plus the `SpinEntry` and `Slider` widgets and their `Number` range) and `color_button` (`ColorButton`, a swatch opening a popover of palette colors and a hex entry); `window` (the top-level window's rounded shape and outline, and its resize band, which reports a `ResizeDirection` for `BeginResize`); it re-exports `Model` and `ModelColor`, the types the slider takes |

Test it alone with `cargo test -p shade-ui-kit`. Snapshot baselines live in
`tests/ui-kit/snapshots/`; rewrite them with `SHADE_UPDATE_SNAPSHOTS=1` (docs/development.md).
