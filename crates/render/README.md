# anchan-render

The CPU renderer that turns a Snap document into RGBA for export, clipboard, CLI and thumbnails.

| Module | What it holds |
|---|---|
| `codec` | `encode(image, Format, quality)`: PNG (lossless, through `anchan-core`), JPEG (`jpeg-encoder`, laid over white, quality 1 to 100, default 90) and lossless WebP (`image-webp`, at most 16384 px a side). Render at the scale first, then encode |
| `pipeline` | `Renderer::render(&Scene, scale)`: the one renderer for preview, export, clipboard and CLI. Draws the frame, then the cropped and rotated screenshot, then each annotation through its kind's module. Sizes are checked before allocating (at most 65536 px a side and 2^28 px), and anything larger is refused with `bad_params`. `Renderer::base` draws everything but the annotations once, and `Renderer::render_on` draws the annotations on a copy of it (the same pixels as `render_pixmap`), for a preview that redraws only what an edit changes |
| `frame` | `Frame` and `Layout`: background (none, solid, linear, radial or conic gradient, image), padding, corner radius, shadow, border, aspect ratio (only adds canvas) and auto balance of margins, laid out at 1x |
| `shapes` | pen, highlighter, line, arrow, rectangle and oval: round-capped strokes, solid, dashed (`3w` on, `2w` off) or dotted (dots `2w` apart), arrowheads (none, end, both) on the `anchan_core::arrow` path, a black or white contrast outline and a soft shadow for lines and arrows, and optional fills with a corner radius for rectangles |
| `annot_text` | text annotations (face, size, bold, italic, alignment, color, multi-line) with a background of none, pill, box (corner radius) or glyph outline at an opacity, and number badges (a filled circle with its number centered in bold, shrunk to fit). Each is drawn upright, then placed with the source-to-output quarter turn without resampling |
| `hide` | blur (three box blurs, radius 1 to 20 source px by strength), pixelate (blocks 4 to 40 source px, anchored at the hide's corner) and redact (a solid, always opaque box), each as a rectangle, rounded rectangle or ellipse, sampled live from the source and clipped to the shot crop. Before drawing, the pipeline paints every source pixel under a redact in its color, so nothing under a redact reaches the output at any scale |
| `fonts` | the bundled Adwaita Sans (variable) and Adwaita Mono in `assets/fonts/` (OFL-1.1, see `assets/fonts/OFL.txt`), shared with `ui-kit` so the UI and exports use one font set |
| `text` | `TextEngine`: lays out multi-line text (family, size, bold, italic, alignment, wrap width) with `cosmic-text` and draws it onto a `tiny-skia` pixmap. Only the bundled fonts are loaded; italic is a slant of the upright face |
| `raster` (private) | the helpers the draw modules share: solid paints, `tiny-skia` rects, rounded rects, and the alpha box blur and buffer limit behind the frame and annotation shadows |

`render` and `doc` share layer L1, so `Scene` and `Frame` are the renderer's own types; a
higher crate maps an `anchan_doc::Document` onto them. At 1x the screenshot's pixels are copied
exactly; other scales resample it with bicubic filtering.

Test it alone with `cargo test -p anchan-render`. Fingerprint baselines live in
`tests/render/fingerprints/`; rewrite them with `ANCHAN_UPDATE_FINGERPRINTS=1`
(docs/development.md).
