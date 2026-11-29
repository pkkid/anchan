# shade-platform

Platform traits (screen, color sampler, clipboard, shortcuts, tray, notifier) and the Fixture
backend. The engine reaches the desktop only through this crate; real backends live in the
`platform-*` crates. This crate calls no OS desktop API.

| Module | What it holds |
|---|---|
| `traits` | `ScreenSource`, `ColorSampler`, `Clipboard`, `Shortcuts`, `Tray`, `Notifier`, and the data they pass (`CaptureRequest`, `Screenshot`, `ClipboardData`, `Shortcut`, `TrayMenu`, `Notification`). |
| `platform` | `Platform`, the handle a `Session` holds: one boxed service per trait, built from `Services` or from a `Fixture`. |
| `fixture` | `Fixture`, every trait from files and memory. |
| `image` | `RgbaImage` (8-bit straight-alpha RGBA, capped at 2^28 px) and PNG decode and encode. |

## Errors

Every call returns `shade_core::Error`. `unsupported` means this platform or compositor cannot
do it, `cancelled` that the user dismissed the dialog or loupe, `permission_denied` that a
portal refused.

## The Fixture

Clones of a `Fixture` share one state. A test keeps one clone to script the fake desktop and
check what happened, and hands `Platform::fixture(&fx)` to the session.

- **Screen**: `Fixture::from_screen_file(path)` (the CLI's `--screen fixture.png`, any PNG
  color type) or `Fixture::with_screen(image)`. Without a screen, capture and pick answer
  `unsupported`, which is what a plain headless session gets (`Platform::default()`).
- **Capture**: `Screen` returns the whole image. `Area` and `Window` return the rectangle set
  with `set_area` / `set_window` (the whole screen when unset); a rectangle off the screen
  answers `cancelled`. The scale factor comes from `set_scale` (1 by default).
- **Pick** returns the pixel under `set_pointer(x, y)`; off the screen answers `cancelled`.
- **Clipboard** is in memory: `clipboard()` and `set_clipboard()` act as another app would.
- **Shortcuts**: `press(accel)` queues the bound command for `take_activations`.
- **Tray**: `tray()` shows the menu; `click_tray(command)` queues a click for `take_clicks`.
- **Notifier**: `notifications()` lists what was shown.

Test it alone with `cargo test -p shade-platform`.
