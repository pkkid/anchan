# anchan-core

Shared ids, geometry (f64, physical px plus scale factor), color types, the RGBA image type and
errors. This is the vocabulary every other Anchan crate builds on. It does no I/O and has no
platform code.

| Module | What it holds |
|---|---|
| `app` | The app identity: id, D-Bus name and path, name, binary and version. |
| `geometry` | `Point`, `Size`, `Rect` in f64 physical pixels, `PixelRect` on the integer grid, and `ScaleFactor` for logical to physical conversion. |
| `arrow` | Arrow geometry shared by the editor and the renderer: `Route` (straight, curved, elbow), the default bend, and `path`, the polyline an arrow follows, so hit testing and drawing agree. |
| `color` | `Color`: f64 sRGB channels plus straight alpha, each in `0.0..=1.0`. |
| `image` | `RgbaImage`: 8-bit straight-alpha RGBA, capped at 2^28 px (`MAX_PIXELS`), with PNG decode and encode in memory. `anchan-platform` re-exports it. |
| `ids` | Typed ids: `AnnotationId`, `PaletteId`, `ColorEntryId`. |
| `error` | The shared `Error` (`code` plus `message`), `ErrorCode` with the codes from docs/architecture.md §3, and `ValueError` for rejected values. |
| `clock` | The `Clock` trait (`now` and `sleep`), `SystemClock`, and `ManualClock` for tests, whose `sleep` advances it at once. |
| `testing` | Test support shared by every crate, such as the property-test case count. |

## Rules the types enforce

- Values are checked when built and when deserialized, so an invalid value cannot exist.
  Fields are private; read them through getters.
- Geometry rejects NaN and infinities, magnitudes above `MAX_COORD` (2^30 px) and negative
  sizes. Scale factors lie in `0.125..=16`. These bounds keep every edge finite and make
  `Rect::to_pixel_rect` infallible.
- `Color` rejects NaN and clamps everything else (infinities included) to `0.0..=1.0`.
  Conversions to other color models live in `anchan-color`.
- Ids are capped at 2^53 - 1 so they survive JSON clients that read numbers as f64. The owner
  of a collection allocates them with `next()`.
- Every type is serde-friendly with `deny_unknown_fields`, and has a `schemars` schema for
  command params and MCP.
- Checked constructors return `ValueError`, which converts into `Error` with `bad_params`.

Test it alone with `cargo test -p anchan-core`.
