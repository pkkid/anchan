//! [`PortalSampler`]: [`ColorSampler`] on the Screenshot portal's PickColor call.
//!
//! GNOME shows its own crosshair; the portal answers the picked pixel as sRGB floats.

use anchan_core::{Color, Error, ErrorCode};
use anchan_platform::ColorSampler;

use crate::portal::{DesktopPortal, Parent, PickColorCall, PortalBackend};

/// [`ColorSampler`] over a [`PortalBackend`].
#[derive(Debug, Clone)]
pub struct PortalSampler<B: PortalBackend> {
    backend: B,
    parent: Option<Parent>,
}

/// The real color sampler.
pub type LinuxSampler = PortalSampler<DesktopPortal>;

impl Default for PortalSampler<DesktopPortal> {
    fn default() -> Self {
        PortalSampler::new(DesktopPortal)
    }
}

impl<B: PortalBackend> PortalSampler<B> {
    /// A sampler over `backend`, with no parent window.
    pub fn new(backend: B) -> PortalSampler<B> {
        PortalSampler {
            backend,
            parent: None,
        }
    }

    /// The window the picker belongs to.
    pub fn set_parent(&mut self, parent: Option<Parent>) {
        self.parent = parent;
    }

    /// The backend, to inspect a fake.
    pub fn backend(&self) -> &B {
        &self.backend
    }
}

impl<B: PortalBackend> ColorSampler for PortalSampler<B> {
    fn pick(&mut self) -> Result<Color, Error> {
        let call = PickColorCall {
            parent: self.parent.clone(),
        };
        let rgb = self.backend.pick_color(&call)?;
        color_of(rgb)
    }
}

/// The portal's sRGB floats as an opaque [`Color`]. Values a hair outside `0..=1` (rounding in
/// the desktop) are clamped; a NaN or infinity is `io`.
pub fn color_of([r, g, b]: [f64; 3]) -> Result<Color, Error> {
    if ![r, g, b].iter().all(|v| v.is_finite()) {
        return Err(Error::new(
            ErrorCode::Io,
            format!("the portal answered an invalid color ({r}, {g}, {b})"),
        ));
    }
    Color::rgb(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)).map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("the portal answered an invalid color: {e}"),
        )
    })
}
