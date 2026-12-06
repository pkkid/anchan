# anchan-doc

The Snap document: source image, frame settings, ordered annotations and invertible operations
(docs/architecture.md §6). It depends on `anchan-core` only, does no I/O and draws nothing.

| Module | What it holds |
|---|---|
| `document` | `Document` (source image, frame, `Crop` for the shot and the export, `Rotation` in quarter turns, annotations bottom to top), `next_annotation_id`, `number_of` for step badges. |
| `annotation` | `Annotation` (`AnnotationId` plus `Shape`), one `Shape` variant per kind (pen, highlighter, line, arrow, rect, oval, text, number, hide) with geometry in source-image pixels, `AnnotationKind`, and the bounded `Points` and `Text`. |
| `style` | A typed style per kind (`StrokeStyle`, `LineStyle`, `ArrowStyle`, `ShapeStyle`, `TextStyle`, `NumberStyle`, `HideStyle`) and the bounded numbers they use (`StrokeWidth`, `Px`, `Opacity`, `Percent`, `FontSize`). |
| `frame` | `FrameSettings`: background (none, solid, gradient, image), padding, radius, shadow, border, aspect (`auto` or `"W:H"`) and balance. |
| `ops` | `Op` (add, update, move, delete, reorder, arrange, clear, set frame field, crop, rotate, batch) and `Document::apply`, which returns the inverse. |
| `file` | The `.anchan` JSON format (`Document::to_anchan`, `Document::from_anchan`) and `EmbeddedImage`, a PNG kept as read plus its decoded pixels. |

## Rules the types enforce

- Every number is a bounded newtype checked when built and when deserialized, so NaN,
  infinities and absurd values are refused. Every object refuses unknown fields.
- A document has unique annotation ids, at most `MAX_ANNOTATIONS`, and a shot crop inside the
  source image. Annotation geometry stays within core's `MAX_COORD`.
- `apply` leaves the document unchanged when it refuses an op. The inverse it returns restores
  the document exactly: a move undoes by restoring the old annotations, never by moving back,
  so float rounding cannot drift. Batches apply all or nothing and nest at most
  `MAX_BATCH_DEPTH` deep.
- A number badge's number is its position among the badges, so deleting one renumbers the rest.
- `.anchan` files are compact JSON with `"format":"anchan","version":1`. The embedded PNG keeps
  its original bytes, so a file Anchan wrote reads back and writes out byte for byte. Other
  versions, broken base64 or PNG, and files over `MAX_ANCHAN_BYTES` fail with `bad_params`.

Test it alone with `cargo test -p anchan-doc`. `tests/doc/ops.rs` holds the property test that
any op sequence undone in reverse restores the document; `tests/doc/support.rs` holds the
document strategies and fixtures the test modules share.
