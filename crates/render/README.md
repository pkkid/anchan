# shade-render

The CPU renderer that turns a Snap document into RGBA for export, clipboard, CLI and thumbnails.

| Module | What it holds |
|---|---|
| `fonts` | the bundled Adwaita Sans (variable) and Adwaita Mono in `assets/fonts/` (OFL-1.1, see `assets/fonts/OFL.txt`), shared with `ui-kit` so the UI and exports use one font set |
| `text` | `TextEngine`: lays out multi-line text (family, size, bold, italic, alignment, wrap width) with `cosmic-text` and draws it onto a `tiny-skia` pixmap. Only the bundled fonts are loaded; italic is a slant of the upright face |

Test it alone with `cargo test -p shade-render`. Fingerprint baselines live in
`tests/render/fingerprints/`; rewrite them with `SHADE_UPDATE_FINGERPRINTS=1`
(docs/development.md).
