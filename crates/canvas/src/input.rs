//! Abstract input: pointer, key and wheel events in document coordinates, plus the view
//! transform that relates them to the screen.
//!
//! Positions arrive as raw `f64` because they come from a toolkit and may be hostile (NaN,
//! infinities, absurd magnitudes). [`Pos::to_point`] is the one place they are checked:
//! non-finite positions are dropped and finite ones are clamped into core's geometry bounds,
//! so everything past the controller works with valid [`Point`]s.
//!
//! Document coordinates are source-image pixels, the space annotations live in
//! (docs/architecture.md §6). Screen sizes such as the 10 px handle are converted with the
//! [`View`] zoom, so a handle stays 10 screen pixels at every zoom.

use shade_core::Point;
use shade_core::geometry::MAX_COORD;

/// A position in document coordinates, unchecked.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pos {
    /// Horizontal, in source-image pixels.
    pub x: f64,
    /// Vertical, in source-image pixels.
    pub y: f64,
}

impl Pos {
    /// A position.
    pub const fn new(x: f64, y: f64) -> Pos {
        Pos { x, y }
    }

    /// The checked point: `None` when either coordinate is not finite, otherwise clamped to
    /// `±MAX_COORD`.
    pub fn to_point(self) -> Option<Point> {
        if !self.x.is_finite() || !self.y.is_finite() {
            return None;
        }
        Point::new(
            self.x.clamp(-MAX_COORD, MAX_COORD),
            self.y.clamp(-MAX_COORD, MAX_COORD),
        )
        .ok()
    }
}

impl From<Point> for Pos {
    fn from(p: Point) -> Pos {
        Pos::new(p.x(), p.y())
    }
}

/// Modifier keys held during an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    /// Shift: constrain (15 degree angles, squares and circles, straight strokes).
    pub shift: bool,
    /// Ctrl (Cmd on macOS): add to the selection; with the wheel, zoom.
    pub ctrl: bool,
    /// Alt (Option on macOS): draw from the center.
    pub alt: bool,
}

impl Modifiers {
    /// No modifiers.
    pub const NONE: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: false,
    };

    /// Only Shift.
    pub const SHIFT: Modifiers = Modifiers {
        shift: true,
        ctrl: false,
        alt: false,
    };

    /// Only Ctrl.
    pub const CTRL: Modifiers = Modifiers {
        shift: false,
        ctrl: true,
        alt: false,
    };

    /// Only Alt.
    pub const ALT: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: true,
    };

    /// True when no modifier is held.
    pub fn is_none(self) -> bool {
        self == Modifiers::NONE
    }
}

/// A pointer button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// The main button (left, or a touch or pen contact). Only this one drags.
    Primary,
    /// The context menu button (right).
    Secondary,
    /// The middle button.
    Middle,
}

/// A key, as far as the canvas cares. Text input arrives as [`Key::Char`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Esc: steps back.
    Escape,
    /// Enter or Return.
    Enter,
    /// Delete.
    Delete,
    /// Backspace.
    Backspace,
    /// Tab.
    Tab,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// A character, already shifted by the keyboard layout.
    Char(char),
}

/// One input event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    /// A button went down.
    PointerDown {
        /// Where.
        pos: Pos,
        /// Which button.
        button: Button,
        /// Modifiers held.
        mods: Modifiers,
    },
    /// The pointer moved, with or without a button held.
    PointerMove {
        /// Where.
        pos: Pos,
        /// Modifiers held.
        mods: Modifiers,
    },
    /// A button went up.
    PointerUp {
        /// Where.
        pos: Pos,
        /// Which button.
        button: Button,
        /// Modifiers held.
        mods: Modifiers,
    },
    /// The pointer left the canvas.
    PointerLeave,
    /// The modifiers changed without the pointer moving (Shift pressed mid-drag).
    Modifiers(Modifiers),
    /// A key was pressed.
    Key {
        /// Which key.
        key: Key,
        /// Modifiers held.
        mods: Modifiers,
    },
    /// The wheel turned. Positive `dy` is away from the user (scroll up).
    Wheel {
        /// Pointer position.
        pos: Pos,
        /// Horizontal steps.
        dx: f64,
        /// Vertical steps.
        dy: f64,
        /// Modifiers held.
        mods: Modifiers,
    },
}

/// The view transform: how document coordinates map to screen pixels.
///
/// `screen = doc * zoom + origin`, where `zoom` is screen pixels per document pixel. Zoom is
/// pure view state kept by the UI (docs/architecture.md §3); the canvas only needs it to turn
/// screen sizes (handle radius, hit slop, snap distance) into document units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    zoom: f64,
    origin_x: f64,
    origin_y: f64,
}

impl View {
    /// The smallest zoom the canvas accepts.
    pub const MIN_ZOOM: f64 = 1.0 / 64.0;
    /// The largest zoom the canvas accepts.
    pub const MAX_ZOOM: f64 = 256.0;

    /// A view. A non-finite zoom becomes 1 and the zoom is clamped to
    /// [`MIN_ZOOM`](Self::MIN_ZOOM)..=[`MAX_ZOOM`](Self::MAX_ZOOM); a non-finite origin
    /// becomes 0.
    pub fn new(zoom: f64, origin_x: f64, origin_y: f64) -> View {
        let zoom = if zoom.is_finite() { zoom } else { 1.0 };
        let finite = |v: f64| {
            if v.is_finite() {
                v.clamp(-MAX_COORD, MAX_COORD)
            } else {
                0.0
            }
        };
        View {
            zoom: zoom.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM),
            origin_x: finite(origin_x),
            origin_y: finite(origin_y),
        }
    }

    /// Screen pixels per document pixel.
    pub fn zoom(self) -> f64 {
        self.zoom
    }

    /// A length of `px` screen pixels, in document pixels.
    pub fn doc_len(self, px: f64) -> f64 {
        px / self.zoom
    }

    /// The document position under the screen pixel `(x, y)`.
    pub fn to_doc(self, x: f64, y: f64) -> Pos {
        Pos::new(
            (x - self.origin_x) / self.zoom,
            (y - self.origin_y) / self.zoom,
        )
    }

    /// The screen pixel over document position `p`.
    pub fn to_screen(self, p: Point) -> (f64, f64) {
        (
            p.x() * self.zoom + self.origin_x,
            p.y() * self.zoom + self.origin_y,
        )
    }
}

impl Default for View {
    /// 1:1, with the document at the screen origin.
    fn default() -> View {
        View::new(1.0, 0.0, 0.0)
    }
}

/// How far, in screen pixels, a pointer may move before a press counts as a drag.
pub const DRAG_THRESHOLD_PX: f64 = 3.0;

/// The least reach, in screen pixels, of a hit test on a stroke (a thicker stroke reaches
/// half its width), and the slop added around boxes, badges and hides.
pub const HIT_SLOP_PX: f64 = 6.0;
