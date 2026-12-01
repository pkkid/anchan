# shade-platform

Platform traits (screen, monitors, color sampler, clipboard, shortcuts, tray, notifier, appearance, file
chooser, single instance, launcher, window effects) and the Fixture backend. The engine reaches the desktop only through this crate; real backends live in the
`platform-*` crates. This crate calls no OS desktop API.

| Module | What it holds |
|---|---|
| `traits` | `ScreenSource`, `Monitors`, `ColorSampler`, `Clipboard`, `Shortcuts`, `Tray`, `Notifier`, `Appearance`, `FileChooser`, `Instance`, `Launcher` (with the `RUN_TIMEOUT` and `MAX_RUN_OUTPUT` defaults), `WindowEffects` and `NativeWindow`, and the data they pass (`RegionRect`, `CaptureRequest`, `Screenshot`, `ClipboardData`, `Shortcut`, `TrayMenu`, `Notification`, `ColorScheme`, `FileRequest`, `FileFilter`, `Role`, `InstanceRequest`, `Incoming`). |
| `monitor` | `Monitor` and `MonitorLayout`: where each monitor sits in the desktop's logical coordinates and its scale, and `MonitorLayout::pixel_rect`, the pixels of one monitor in a whole-desktop screenshot (the union of the logical rectangles scaled to the image, so it holds for side-by-side, mixed and fractional scales and negative origins). |
| `platform` | `Platform`, the handle a `Session` holds: one boxed service per trait, built from `Services` (plus `with_launcher`, `with_effects` and `with_monitors`) or from a `Fixture`. |
| `fixture` | `Fixture`, every trait from files and memory, and `Service`, to script failures. |
| `image` | A re-export of `shade_core::image` (`RgbaImage`, `MAX_PIXELS`), which moved to `shade-core` in M3.1 so the Snap document and the renderer share it. Platform paths such as `shade_platform::RgbaImage` still work. |

## The newer traits

- **`Appearance`**: `color_scheme()` (`Light`, `Dark` or `NoPreference`) and `accent()` (an
  optional `Color`), from the Settings portal on GNOME.
- **`FileChooser`**: `open(FileRequest)` and `save(FileRequest)`, where a request has a
  `title`, `filters` (`FileFilter { name, patterns }`) and a `suggested_name` for saving. They
  return the chosen path, or `cancelled` when the dialog is dismissed.
- **`Instance`**: `acquire()` claims the app name and returns `Role::Primary` or
  `Role::Secondary`. A secondary calls `forward(InstanceRequest { id, params })` (params as
  JSON object text) and gets the primary's envelope back as JSON text, or `io` when the
  primary does not answer. The primary calls `take_requests()` each frame and answers each
  `Incoming` with `reply(envelope)`.
- **`Launcher`**: `run_command(cmdline, file)` runs the user's upload command as a shell
  command line, with the file as `$1` and in `$SHADE_FILE` and no standard input, and returns
  its standard output. A non-zero exit, a kill, a run past the timeout (`RUN_TIMEOUT`, 60 s by
  default) or output over the cap (`MAX_RUN_OUTPUT`, 1 MiB by default) is `io`, with the
  command's standard error in the message. `open_with(file)` asks the desktop which app opens
  the file; a dismissed chooser is `cancelled`. `Platform::new` starts with a Fixture launcher
  that runs nothing; a backend sets its own with `Platform::with_launcher`.
- **`WindowEffects`**: `set_background_blur(window, Some(region) | None)` blurs what is behind
  the union of `region`'s `RegionRect`s (surface coordinates, logical pixels) of `window`, or
  drops the blur. `window` is a `NativeWindow` (any `HasWindowHandle + HasDisplayHandle`, such
  as `eframe::Frame`); the crate re-exports `raw_window_handle`. `unsupported` where the window
  system or compositor cannot blur. `Platform::new` starts with a Fixture (no blur); a backend
  sets its own with `Platform::with_effects`.
- **`Monitors`**: `layout()` is every monitor with its logical rectangle and scale, so a
  whole-desktop screenshot can be split per monitor. An empty layout (or `unsupported`) means
  the platform cannot tell; callers then take the screenshot to be one monitor.
  `Platform::new` starts with a Fixture (empty); a backend sets its own with
  `Platform::with_monitors`.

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
- **Appearance**: `set_appearance(scheme, accent)`; by default no preference and no accent.
- **File chooser**: `set_chosen_file(Some(path))` answers that path for open and save; with
  none set it answers `cancelled`. `file_requests()` lists the dialogs asked for.
- **Instance**: the first `acquire` across clones is `Primary`, later ones `Secondary`
  (`set_other_instance(true)` makes the first one `Secondary`). `forward` queues the request
  for `take_requests` on another clone and blocks until it is answered, so a test runs the
  secondary on a thread. Dropping an `Incoming` unanswered fails the forward with `io`.
- **Launcher**: runs nothing. `set_command_output(Some(text))` is what `run_command` answers
  (with none set it answers `unsupported`); `commands()` lists each `(cmdline, file)` run and
  `opened()` each file handed to `open_with`, which always succeeds. Script a failed command, a
  timeout or a dismissed chooser with `fail_next(Service::Launcher, code)`.
- **Monitors**: `set_monitors(vec![...])` scripts the layout, and the screen image is then
  the whole desktop as `MonitorLayout::pixel_rect` maps it; empty (unknown) by default.
  `fail_next(Service::Monitors, code)` fails the next `layout()`.
- **Window effects**: record every blur request (`blur_requests()`) and answer `unsupported`
  until `set_blur_supported(true)`; `fail_next(Service::Effects, code)` fails the next one.
- **Scripted failures**: `fail_next(Service::Screen, ErrorCode::Cancelled)` makes the next call
  to that service fail with that code, once (queue several to fail several calls). This is how
  tests reach the `cancelled` and `permission_denied` paths of capture, pick and file choice.

Test it alone with `cargo test -p shade-platform`.
