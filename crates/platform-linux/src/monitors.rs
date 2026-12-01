//! The monitor layout on Wayland: every `wl_output` with its `xdg-output` logical rectangle.
//!
//! [`WaylandMonitors`] opens a short connection of its own to the compositor named by
//! `WAYLAND_DISPLAY` (never `WAYLAND_SOCKET`, which belongs to winit), binds each output and
//! `zxdg_output_manager_v1`, waits two round trips for their events, and closes it again. The
//! logical position and size come from `xdg-output`, the physical size from the output's
//! current mode, so the scale is exact under fractional scaling too (`wl_output.scale` is only
//! the integer buffer scale). [`layout_of`] turns what was heard into a [`MonitorLayout`] and
//! is the part under test; the connection itself needs a compositor and is checked by hand.

use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use shade_core::{Error, ErrorCode};
use shade_platform::{Monitor, MonitorLayout, Monitors};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_output::{self, Transform, WlOutput};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_manager_v1::ZxdgOutputManagerV1;
use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_v1::{self, ZxdgOutputV1};

/// [`Monitors`] over Wayland's `xdg-output`. Off Wayland, or on a compositor without
/// `xdg-output`, the layout is `unsupported`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WaylandMonitors;

impl WaylandMonitors {
    /// The layout source; nothing connects until [`Monitors::layout`] is called.
    pub fn new() -> WaylandMonitors {
        WaylandMonitors
    }
}

/// What one output told us. Every field is optional: a compositor may skip events.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutputInfo {
    /// `wl_output.name` (version 4) or `xdg_output.name`.
    pub name: Option<String>,
    /// The current mode's size, in physical pixels, before the transform.
    pub mode: Option<(i32, i32)>,
    /// Whether the transform turns the output a quarter (so the mode's width is its height).
    pub turned: bool,
    /// `wl_output.scale`, the integer buffer scale.
    pub buffer_scale: i32,
    /// `xdg_output.logical_position`.
    pub logical_position: Option<(i32, i32)>,
    /// `xdg_output.logical_size`.
    pub logical_size: Option<(i32, i32)>,
}

fn unsupported(why: impl std::fmt::Display) -> Error {
    Error::new(
        ErrorCode::Unsupported,
        format!("the monitor layout is unavailable: {why}"),
    )
}

/// The layout from what the outputs told us, in their order. An output without a logical
/// rectangle is left out. Its scale is the physical width over the logical width (the mode
/// turned by the transform), or the buffer scale when the mode is unknown. A nameless output
/// is called `output-<n>`.
pub fn layout_of(outputs: &[OutputInfo]) -> MonitorLayout {
    let monitors = outputs
        .iter()
        .enumerate()
        .filter_map(|(i, o)| {
            let (x, y) = o.logical_position?;
            let (w, h) = o.logical_size?;
            let width = u32::try_from(w).ok()?;
            let height = u32::try_from(h).ok()?;
            let physical_width = o.mode.map(|(mw, mh)| if o.turned { mh } else { mw });
            let scale = match physical_width {
                Some(pw) if pw > 0 && width > 0 => f64::from(pw) / f64::from(width),
                _ => f64::from(o.buffer_scale.max(1)),
            };
            Some(Monitor {
                name: o.name.clone().unwrap_or_else(|| format!("output-{i}")),
                x,
                y,
                width,
                height,
                scale,
            })
        })
        .collect();
    MonitorLayout::new(monitors)
}

/// The compositor's socket: `WAYLAND_DISPLAY`, absolute or under `XDG_RUNTIME_DIR`.
fn socket_path() -> Result<PathBuf, Error> {
    let display = std::env::var_os("WAYLAND_DISPLAY")
        .filter(|d| !d.is_empty())
        .ok_or_else(|| unsupported("Shade is not running on Wayland"))?;
    let display = PathBuf::from(display);
    if display.is_absolute() {
        return Ok(display);
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|d| !d.is_empty())
        .ok_or_else(|| unsupported("XDG_RUNTIME_DIR is not set"))?;
    Ok(PathBuf::from(runtime).join(display))
}

impl Monitors for WaylandMonitors {
    fn layout(&mut self) -> Result<MonitorLayout, Error> {
        let path = socket_path()?;
        let stream = UnixStream::connect(&path)
            .map_err(|e| unsupported(format!("cannot reach {}: {e}", path.display())))?;
        let conn = Connection::from_socket(stream).map_err(unsupported)?;
        let (globals, mut queue) = registry_queue_init::<Heard>(&conn).map_err(unsupported)?;
        let qh = queue.handle();
        let manager: ZxdgOutputManagerV1 = globals
            .bind(&qh, 1..=3, ())
            .map_err(|_| unsupported("the compositor lacks xdg-output"))?;
        let mut heard = Heard::default();
        let outputs: Vec<_> = globals
            .contents()
            .clone_list()
            .into_iter()
            .filter(|g| g.interface == WlOutput::interface().name)
            .collect();
        for (i, global) in outputs.into_iter().enumerate() {
            let output: WlOutput =
                globals
                    .registry()
                    .bind(global.name, global.version.min(4), &qh, i);
            manager.get_xdg_output(&output, &qh, i);
            heard.outputs.push(OutputInfo::default());
        }
        // The first round trip binds; the second carries every output's events.
        for _ in 0..2 {
            queue.roundtrip(&mut heard).map_err(unsupported)?;
        }
        Ok(layout_of(&heard.outputs))
    }
}

/// The events heard so far, one entry per bound output (the user data is its index).
#[derive(Debug, Default)]
struct Heard {
    outputs: Vec<OutputInfo>,
}

impl Dispatch<WlRegistry, GlobalListContents> for Heard {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZxdgOutputManagerV1, ()> for Heard {
    fn event(
        _: &mut Self,
        _: &ZxdgOutputManagerV1,
        _: <ZxdgOutputManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlOutput, usize> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(o) = heard.outputs.get_mut(*index) else {
            return;
        };
        match event {
            wl_output::Event::Geometry { transform, .. } => {
                o.turned = matches!(
                    transform,
                    WEnum::Value(
                        Transform::_90
                            | Transform::_270
                            | Transform::Flipped90
                            | Transform::Flipped270
                    )
                );
            }
            wl_output::Event::Mode {
                flags,
                width,
                height,
                ..
            } => {
                let current = match flags {
                    WEnum::Value(f) => f.contains(wl_output::Mode::Current),
                    WEnum::Unknown(bits) => bits & 1 != 0,
                };
                if current {
                    o.mode = Some((width, height));
                }
            }
            wl_output::Event::Scale { factor } => o.buffer_scale = factor,
            wl_output::Event::Name { name } => o.name = Some(name),
            _ => {}
        }
    }
}

impl Dispatch<ZxdgOutputV1, usize> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(o) = heard.outputs.get_mut(*index) else {
            return;
        };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => o.logical_position = Some((x, y)),
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                o.logical_size = Some((width, height));
            }
            // `wl_output.name` wins when both are sent.
            zxdg_output_v1::Event::Name { name } => {
                o.name.get_or_insert(name);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(name: &str, pos: (i32, i32), logical: (i32, i32), mode: (i32, i32)) -> OutputInfo {
        OutputInfo {
            name: Some(name.into()),
            mode: Some(mode),
            turned: false,
            buffer_scale: 1,
            logical_position: Some(pos),
            logical_size: Some(logical),
        }
    }

    #[test]
    fn scales_come_from_the_mode_over_the_logical_size() {
        let layout = layout_of(&[
            output("eDP-1", (0, 0), (2048, 1280), (2560, 1600)),
            output("DP-1", (2048, 0), (1920, 1080), (1920, 1080)),
        ]);
        let m = layout.monitors();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].name, "eDP-1");
        assert_eq!((m[0].width, m[0].height, m[0].scale), (2048, 1280, 1.25));
        assert_eq!((m[1].x, m[1].scale), (2048, 1.0));
    }

    #[test]
    fn a_turned_output_uses_the_modes_height_as_its_width() {
        let mut o = output("DP-2", (-1080, 0), (1080, 1920), (1920, 1080));
        o.turned = true;
        let layout = layout_of(&[o]);
        assert_eq!(layout.monitors()[0].scale, 1.0);
        assert_eq!(layout.monitors()[0].x, -1080);
    }

    #[test]
    fn missing_events_fall_back_or_drop_the_output() {
        let mut no_mode = output("A", (0, 0), (1280, 720), (0, 0));
        no_mode.mode = None;
        no_mode.buffer_scale = 2;
        no_mode.name = None;
        let mut no_rect = output("B", (0, 0), (10, 10), (10, 10));
        no_rect.logical_size = None;
        let layout = layout_of(&[no_mode, no_rect]);
        assert_eq!(layout.len(), 1, "no logical size: left out");
        assert_eq!(layout.monitors()[0].name, "output-0");
        assert_eq!(layout.monitors()[0].scale, 2.0, "the buffer scale");
    }
}
