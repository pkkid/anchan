//! Window effects on Wayland: the ruler's background blur through `ext-background-effect-v1`
//! (GNOME 51, Plasma 6.7).
//!
//! The request must go out on the connection that owns the window's `wl_surface`, which is
//! winit's. eframe and winit have no API for this protocol, so [`WaylandEffects`] takes the
//! window's documented raw handles (`eframe::Frame` of the root viewport), opens a second handle
//! on that `wl_display` (libwayland, loaded with dlopen) with its own event queue, binds
//! `ext_background_effect_manager_v1` there, and names the surface from the window handle.
//! Every use of the display and surface happens inside a call, while their handles are
//! borrowed, so they are valid by the raw-window-handle contract.
//!
//! Setting a blur region on a destroyed surface is a protocol error that would end the
//! connection, so an effect whose surface is gone is only ever destroyed, which the protocol
//! always allows.

use std::collections::HashMap;
use std::mem::ManuallyDrop;

use shade_core::{Error, ErrorCode};
use shade_platform::raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use shade_platform::{NativeWindow, RegionRect, WindowEffects};
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::{
    self, Capability, ExtBackgroundEffectManagerV1,
};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::{
    self, ExtBackgroundEffectSurfaceV1,
};

/// [`WindowEffects`] over Wayland's `ext-background-effect-v1`, on the window's own connection.
/// Off Wayland (X11), or on a compositor without the protocol or its blur capability, every
/// request answers `unsupported`.
#[derive(Debug, Default)]
pub struct WaylandEffects {
    /// Never dropped: dropping it would destroy its proxies and event queue on the display,
    /// which may be gone by then (winit closes it when its event loop ends). Its few objects
    /// live as long as the process anyway.
    bound: Option<ManuallyDrop<Bound>>,
    /// The display a bind failed on, so it is not tried again every frame.
    failed: Option<usize>,
}

/// The protocol objects bound on one display.
#[derive(Debug)]
struct Bound {
    display: usize,
    conn: Connection,
    queue: EventQueue<Caps>,
    compositor: WlCompositor,
    manager: ExtBackgroundEffectManagerV1,
    /// One effect object per surface (by address), with the surface it was made for.
    effects: HashMap<usize, (WlSurface, ExtBackgroundEffectSurfaceV1)>,
}

/// What the manager says it can do (its `capabilities` event).
#[derive(Debug, Default)]
struct Caps {
    blur: bool,
}

fn unsupported(why: &str) -> Error {
    Error::new(
        ErrorCode::Unsupported,
        format!("background blur is unavailable: {why}"),
    )
}

impl WaylandEffects {
    /// Effects with nothing bound yet; the first request binds on its window's display.
    pub fn new() -> WaylandEffects {
        WaylandEffects::default()
    }

    /// The bound protocol on `display`, binding it the first time.
    fn bound(&mut self, display: usize) -> Result<&mut Bound, Error> {
        if self.failed == Some(display) {
            return Err(unsupported("the compositor cannot blur behind windows"));
        }
        if self.bound.as_ref().is_some_and(|b| b.display != display) {
            // Left undropped (see `bound`): the old display may be gone.
            self.bound = None;
        }
        if self.bound.is_none() {
            match Bound::new(display) {
                Ok(bound) => self.bound = Some(ManuallyDrop::new(bound)),
                Err(e) => {
                    self.failed = Some(display);
                    return Err(e);
                }
            }
        }
        self.bound
            .as_deref_mut()
            .ok_or_else(|| unsupported("the compositor cannot blur behind windows"))
    }
}

impl Bound {
    /// Binds the compositor and the effect manager on `display`, and waits for the manager's
    /// capabilities.
    fn new(display: usize) -> Result<Bound, Error> {
        let io = |what: &str, e: &dyn std::fmt::Display| {
            Error::new(ErrorCode::Io, format!("background blur: {what}: {e}"))
        };
        // SAFETY: `display` comes from a borrowed `WaylandDisplayHandle`, valid for the call that
        // binds. The connection is kept, but only used again inside later calls whose own
        // borrowed handle names this same display address, so the display is alive whenever it
        // is used (Shade's one display is winit's, for the life of its event loop; a different
        // display at a freed one's address would need a second event loop, which Shade never
        // makes). It is never dropped (`WaylandEffects::bound`), so nothing touches the display
        // after the last call, and a foreign display is never closed by this handle.
        #[allow(unsafe_code)]
        let backend = unsafe { Backend::from_foreign_display(display as *mut _) };
        let conn = Connection::from_backend(backend);
        let (globals, mut queue) =
            registry_queue_init::<Caps>(&conn).map_err(|e| io("cannot list globals", &e))?;
        let qh = queue.handle();
        let compositor: WlCompositor = globals
            .bind(&qh, 1..=6, ())
            .map_err(|_| unsupported("no wl_compositor"))?;
        let manager: ExtBackgroundEffectManagerV1 = globals
            .bind(&qh, 1..=1, ())
            .map_err(|_| unsupported("the compositor lacks ext-background-effect-v1"))?;
        let mut caps = Caps::default();
        queue
            .roundtrip(&mut caps)
            .map_err(|e| io("no answer from the compositor", &e))?;
        if !caps.blur {
            manager.destroy();
            let _ = conn.flush();
            return Err(unsupported("the compositor does not offer blur"));
        }
        Ok(Bound {
            display,
            conn,
            queue,
            compositor,
            manager,
            effects: HashMap::new(),
        })
    }

    /// Destroys the effects whose surface is gone. Destroying is always allowed.
    fn prune(&mut self) {
        self.effects.retain(|_, (surface, effect)| {
            let keep = surface.is_alive();
            if !keep {
                effect.destroy();
            }
            keep
        });
    }
}

impl WindowEffects for WaylandEffects {
    fn set_background_blur(
        &mut self,
        window: &dyn NativeWindow,
        region: Option<&[RegionRect]>,
    ) -> Result<(), Error> {
        let not_wayland = || unsupported("Shade is not running on Wayland");
        let display = window.display_handle().map_err(|_| not_wayland())?;
        let handle = window.window_handle().map_err(|_| not_wayland())?;
        let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(handle)) =
            (display.as_raw(), handle.as_raw())
        else {
            return Err(not_wayland());
        };
        let bound = self.bound(display.display.as_ptr() as usize)?;
        // Events for this queue are only capability changes; keep it drained.
        let mut caps = Caps { blur: true };
        let _ = bound.queue.dispatch_pending(&mut caps);
        bound.prune();
        let key = handle.surface.as_ptr() as usize;
        // SAFETY: the pointer is the `wl_surface` of a borrowed `WaylandWindowHandle` on the
        // bound display, valid for this call by the raw-window-handle contract. `from_ptr`
        // also checks that the proxy's interface is `wl_surface`.
        #[allow(unsafe_code)]
        let id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), handle.surface.as_ptr().cast()) }
                .map_err(|_| unsupported("the window is not a Wayland surface"))?;
        let surface = WlSurface::from_id(&bound.conn, id)
            .map_err(|_| unsupported("the window is not a Wayland surface"))?;
        if let Some((old, effect)) = bound.effects.get(&key)
            && old != &surface
        {
            // A new surface at a freed one's address.
            effect.destroy();
            bound.effects.remove(&key);
        }
        let qh = bound.queue.handle();
        match region {
            Some(rects) => {
                let wl_region = bound.compositor.create_region(&qh, ());
                for r in rects {
                    wl_region.add(r.x, r.y, r.width, r.height);
                }
                let manager = bound.manager.clone();
                let (_, effect) = bound.effects.entry(key).or_insert_with(|| {
                    let effect = manager.get_background_effect(&surface, &qh, ());
                    (surface.clone(), effect)
                });
                effect.set_blur_region(Some(&wl_region));
                wl_region.destroy();
            }
            None => {
                if let Some((_, effect)) = bound.effects.remove(&key) {
                    effect.destroy();
                }
            }
        }
        bound
            .conn
            .flush()
            .map_err(|e| Error::new(ErrorCode::Io, format!("background blur: {e}")))
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Caps {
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

impl Dispatch<WlCompositor, ()> for Caps {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: <WlCompositor as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlRegion, ()> for Caps {
    fn event(
        _: &mut Self,
        _: &WlRegion,
        _: <WlRegion as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Caps {
    fn event(
        caps: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        event: ext_background_effect_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_background_effect_manager_v1::Event::Capabilities { flags } = event {
            caps.blur = match flags {
                WEnum::Value(flags) => flags.contains(Capability::Blur),
                WEnum::Unknown(bits) => bits & 1 != 0,
            };
        }
    }
}

impl Dispatch<ExtBackgroundEffectSurfaceV1, ()> for Caps {
    fn event(
        _: &mut Self,
        _: &ExtBackgroundEffectSurfaceV1,
        _: ext_background_effect_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_platform::raw_window_handle::{
        DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
    };

    /// A window that is not on Wayland: no handles at all.
    struct NoWindow;

    impl HasWindowHandle for NoWindow {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            Err(HandleError::Unavailable)
        }
    }

    impl HasDisplayHandle for NoWindow {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Err(HandleError::Unavailable)
        }
    }

    #[test]
    fn off_wayland_blur_is_unsupported_and_binds_nothing() {
        let mut fx = WaylandEffects::new();
        let region = [RegionRect {
            x: 0,
            y: 0,
            width: 10,
            height: 10,
        }];
        let err = fx
            .set_background_blur(&NoWindow, Some(&region))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Unsupported);
        assert!(fx.bound.is_none());
    }
}
