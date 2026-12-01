//! Handing the pointer to the compositor to move or resize a window: the main window's header
//! bar and edges, and the ruler's body and ends (docs/architecture.md §4, "Window grabs").
//!
//! Two things in egui and winit make a plain `ViewportCommand` unreliable on Wayland:
//!
//! - egui-winit 0.37 runs [`ViewportCommand::StartDrag`] only while the window has the keyboard
//!   focus. A press on an unfocused window reaches the app before the focus does, so the first
//!   drag on a window that was not focused was dropped and only a second one moved it.
//!   [`WindowGrab`] holds a move until the window reports the focus, while the button is still
//!   down, and drops it on release. [`ViewportCommand::BeginResize`] has no such check and goes
//!   out at once.
//! - Once the compositor owns the pointer it never sends the window the release, so egui still
//!   sees the button down and the widget dragged, and the next press would start no drag.
//!   Sending a grab stops egui's drag ([`egui::Context::stop_dragging`]).
//!
//! The tracker then follows the grab, so the ruler can tell a move or a resize is running
//! ([`active`]): on Wayland the pointer leaves the window when the compositor takes it and comes
//! back when the button is released; elsewhere the window sees the release itself.

use egui::{Context, Id, ResizeDirection, ViewportCommand};

/// What a grab asks the compositor for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Move the window.
    Move,
    /// Resize the window from this edge or corner.
    Resize(ResizeDirection),
}

impl Kind {
    /// The viewport command that hands the pointer to the compositor.
    pub fn command(self) -> ViewportCommand {
        match self {
            Kind::Move => ViewportCommand::StartDrag,
            Kind::Resize(dir) => ViewportCommand::BeginResize(dir),
        }
    }
}

/// Where a grab is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    /// No grab.
    #[default]
    Idle,
    /// A move waits for the window to get the focus.
    Waiting,
    /// The command went out; the compositor has not taken the pointer yet.
    Sent,
    /// The pointer left the window: the compositor is moving or resizing it.
    Away,
}

/// What [`WindowGrab::step`] reads from the window each frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GrabInput {
    /// The window has the keyboard focus (or the platform does not say).
    pub focused: bool,
    /// The primary button is down, as far as the window knows.
    pub down: bool,
    /// The pointer is over the window.
    pub pointer: bool,
    /// A button was pressed this frame.
    pub pressed: bool,
}

impl GrabInput {
    /// The input of the viewport `ctx` is drawing. A window whose focus is unknown counts as
    /// focused.
    pub fn read(ctx: &Context) -> GrabInput {
        ctx.input(|i| GrabInput {
            focused: i.viewport().focused != Some(false),
            down: i.pointer.primary_down(),
            pointer: i.pointer.latest_pos().is_some(),
            pressed: i.pointer.any_pressed(),
        })
    }
}

/// One window's grab, from the press that starts it to the compositor giving the pointer back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowGrab {
    phase: Phase,
    kind: Option<Kind>,
}

impl WindowGrab {
    /// Advances one frame. `start` is a grab the user began this frame. Returns the grab to
    /// send to the compositor now, if any.
    pub fn step(&mut self, start: Option<Kind>, input: GrabInput) -> Option<Kind> {
        if let Some(kind) = start {
            self.kind = Some(kind);
            if kind == Kind::Move && !input.focused {
                self.phase = Phase::Waiting;
                return None;
            }
            self.phase = Phase::Sent;
            return Some(kind);
        }
        match self.phase {
            Phase::Idle => None,
            Phase::Waiting if !input.down => {
                *self = WindowGrab::default();
                None
            }
            Phase::Waiting if input.focused => {
                self.phase = Phase::Sent;
                self.kind
            }
            Phase::Waiting => None,
            // The window saw the release (no compositor grab, or one that never began), or a
            // new press: the grab is over.
            Phase::Sent if !input.down || input.pressed => {
                *self = WindowGrab::default();
                None
            }
            Phase::Sent if !input.pointer => {
                self.phase = Phase::Away;
                None
            }
            Phase::Sent => None,
            // The pointer is back: the compositor let go.
            Phase::Away if input.pointer || input.pressed || !input.down => {
                *self = WindowGrab::default();
                None
            }
            Phase::Away => None,
        }
    }

    /// The grab the compositor is running (or about to), if any.
    pub fn active(&self) -> Option<Kind> {
        match self.phase {
            Phase::Sent | Phase::Away => self.kind,
            Phase::Idle | Phase::Waiting => None,
        }
    }

    /// A move is waiting for the focus.
    pub fn waiting(&self) -> bool {
        self.phase == Phase::Waiting
    }
}

/// Runs the grab `id` of the window `ctx` is drawing for one frame: starts `start`, sends the
/// command when it is due and stops egui's own drag once the compositor has the pointer.
/// Call it every frame the window is drawn, with `None` when nothing started.
pub fn drive(ctx: &Context, id: Id, start: Option<Kind>) {
    let input = GrabInput::read(ctx);
    let mut grab = ctx.data(|d| d.get_temp::<WindowGrab>(id).unwrap_or_default());
    if let Some(kind) = grab.step(start, input) {
        ctx.send_viewport_cmd(kind.command());
        ctx.stop_dragging();
    }
    if grab.waiting() {
        // The focus usually repaints, but do not rely on it while the button is held.
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, grab));
}

/// The grab `id` the compositor is running, if any (see [`WindowGrab::active`]).
pub fn active(ctx: &Context, id: Id) -> Option<Kind> {
    ctx.data(|d| d.get_temp::<WindowGrab>(id))
        .and_then(|g| g.active())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: GrabInput = GrabInput {
        focused: true,
        down: true,
        pointer: true,
        pressed: false,
    };

    #[test]
    fn a_focused_move_goes_out_at_once() {
        let mut g = WindowGrab::default();
        assert_eq!(g.step(Some(Kind::Move), HELD), Some(Kind::Move));
        assert_eq!(g.active(), Some(Kind::Move));
    }

    #[test]
    fn an_unfocused_move_waits_for_the_focus_while_held() {
        let mut g = WindowGrab::default();
        let unfocused = GrabInput {
            focused: false,
            ..HELD
        };
        assert_eq!(g.step(Some(Kind::Move), unfocused), None);
        assert!(g.waiting());
        assert_eq!(g.active(), None);
        assert_eq!(g.step(None, unfocused), None, "still no focus");
        assert_eq!(g.step(None, HELD), Some(Kind::Move), "the focus came");
        assert_eq!(g.step(None, HELD), None, "sent once");
        assert_eq!(g.active(), Some(Kind::Move));
    }

    #[test]
    fn a_move_released_before_the_focus_is_dropped() {
        let mut g = WindowGrab::default();
        let unfocused = GrabInput {
            focused: false,
            ..HELD
        };
        assert_eq!(g.step(Some(Kind::Move), unfocused), None);
        let released = GrabInput {
            down: false,
            ..HELD
        };
        assert_eq!(g.step(None, released), None);
        assert_eq!(g, WindowGrab::default());
        assert_eq!(g.step(None, HELD), None, "a later focus sends nothing");
    }

    #[test]
    fn a_resize_never_waits_for_the_focus() {
        let mut g = WindowGrab::default();
        let east = Kind::Resize(ResizeDirection::East);
        let unfocused = GrabInput {
            focused: false,
            ..HELD
        };
        assert_eq!(g.step(Some(east), unfocused), Some(east));
        assert_eq!(
            east.command(),
            ViewportCommand::BeginResize(ResizeDirection::East)
        );
        assert_eq!(Kind::Move.command(), ViewportCommand::StartDrag);
    }

    #[test]
    fn a_grab_runs_until_the_pointer_comes_back() {
        let mut g = WindowGrab::default();
        g.step(Some(Kind::Move), HELD);
        // Wayland: the compositor takes the pointer, and the window never sees the release.
        let gone = GrabInput {
            pointer: false,
            ..HELD
        };
        assert_eq!(g.step(None, gone), None);
        assert_eq!(g.active(), Some(Kind::Move));
        assert_eq!(g.step(None, gone), None);
        assert_eq!(g.active(), Some(Kind::Move));
        // The button still looks down, but the pointer is back: the move is over.
        assert_eq!(g.step(None, HELD), None);
        assert_eq!(g.active(), None);
    }

    #[test]
    fn a_grab_the_window_sees_released_or_pressed_again_is_over() {
        let mut g = WindowGrab::default();
        g.step(Some(Kind::Move), HELD);
        let released = GrabInput {
            down: false,
            ..HELD
        };
        g.step(None, released);
        assert_eq!(g.active(), None, "a release ends it (X11, or no grab)");

        g.step(Some(Kind::Move), HELD);
        let pressed = GrabInput {
            pressed: true,
            ..HELD
        };
        g.step(None, pressed);
        assert_eq!(g.active(), None, "a new press ends it");
    }

    #[test]
    fn driving_a_grab_sends_its_command_and_stops_egui_dragging() {
        let ctx = Context::default();
        let id = Id::unique("test-grab");
        let run = |start: Option<Kind>| -> Vec<ViewportCommand> {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                drive(ui.ctx(), id, start);
            });
            out.textures_delta.clear();
            out.viewport_output
                .values()
                .flat_map(|v| v.commands.iter().cloned())
                .filter(|c| matches!(c, ViewportCommand::StartDrag))
                .collect()
        };
        assert_eq!(run(Some(Kind::Move)), vec![ViewportCommand::StartDrag]);
        assert!(run(None).is_empty(), "sent once");
    }
}
