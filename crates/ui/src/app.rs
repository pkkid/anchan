//! [`ShadeApp`], the eframe app: it owns the [`Session`], opens and closes a window per tool,
//! applies the `app.appearance` tokens every frame, and quits when the last window closes.
//!
//! Windows:
//!
//! - **Main** (the root viewport): the shared shell showing the Snap or the Pick screen.
//!   `app.open { tool: "snap" | "pick" }` shows it with that screen.
//! - **Mini picker** (`pick-mini`), **ruler**: their own viewports, from `app.open`.
//! - **Loupe**: a full-screen viewport while the session has a loupe (`pick.loupe.open`).
//!
//! Each frame the app runs the queued commands ([`Dispatcher::pump`]), routes keys through the
//! keymap in the focused window's context, draws every open window, then acts on the window
//! requests commands pushed ([`Session::take_window_requests`]). When no window is left it runs
//! `app.quit`, and once the session asks to quit it closes the root viewport.

use egui::{Color32, Ui, ViewportBuilder, ViewportCommand, ViewportId};
use serde_json::{Value, json};
use shade_engine::{CmdError, Context, Keymap, Session, Tool, WindowRequest};
use shade_ui_kit::tokens::ADWAITA_BLUE;
use shade_ui_kit::widgets::{ButtonLayout, WindowButton};
use shade_ui_kit::{Scheme, Tokens, apply};

use crate::dispatch::{Cx, Dispatcher, Run};
use crate::mini::{self, MiniState};
use crate::pick::PickScreen;
use crate::ruler;
use crate::screen::Screen;
use crate::shell::{self, ShellState};
use crate::snap::SnapScreen;
use crate::{keys, loupe};

/// The main window's starting size in points.
pub const MAIN_SIZE: [f32; 2] = [1280.0, 800.0];

/// A Shade window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Window {
    /// The main window with the shell (Snap or Pick).
    Main,
    /// The mini picker.
    Mini,
    /// The ruler.
    Ruler,
    /// The eyedropper's loupe.
    Loupe,
}

/// The Shade app.
pub struct ShadeApp {
    session: Session,
    dispatch: Dispatcher,
    keymap: Keymap,
    tokens: Tokens,
    applied: Option<Tokens>,
    /// The screen the main window shows, or `None` when it is closed.
    main: Option<Tool>,
    mini: bool,
    ruler: bool,
    pick: PickScreen,
    snap: SnapScreen,
    shell: ShellState,
    mini_state: MiniState,
    layout: ButtonLayout,
    quitting: bool,
    root_shown: bool,
}

impl ShadeApp {
    /// An app over `session` with `tool`'s window open. It attaches to the session as its
    /// window, so `Window` commands work.
    pub fn new(mut session: Session, tool: Tool) -> Result<ShadeApp, CmdError> {
        let keymap = Keymap::builtin()?;
        session.set_has_window(true);
        let mut app = ShadeApp {
            session,
            dispatch: Dispatcher::new(),
            keymap,
            tokens: Tokens::adwaita(Scheme::Light, ADWAITA_BLUE),
            applied: None,
            main: None,
            mini: false,
            ruler: false,
            pick: PickScreen::default(),
            snap: SnapScreen::default(),
            shell: ShellState::default(),
            mini_state: MiniState::default(),
            layout: ButtonLayout::gnome_default(),
            quitting: false,
            root_shown: true,
        };
        app.open(tool);
        Ok(app)
    }

    /// Sets the window button layout (GNOME's `button-layout`).
    pub fn set_button_layout(&mut self, layout: ButtonLayout) {
        self.layout = layout;
    }

    /// The session, read only.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The dispatcher: toasts, the busy state and the commands sent.
    pub fn dispatcher(&self) -> &Dispatcher {
        &self.dispatch
    }

    /// Runs a command the way the UI does (see [`Dispatcher::run`]).
    pub fn run(&mut self, id: &str, params: Value) -> Run {
        self.dispatch.run(&mut self.session, id, params)
    }

    /// The tokens of the last frame.
    pub fn tokens(&self) -> Tokens {
        self.tokens
    }

    /// The screen the main window shows, if it is open.
    pub fn main_tool(&self) -> Option<Tool> {
        self.main
    }

    /// Whether a window is open.
    pub fn is_open(&self, window: Window) -> bool {
        match window {
            Window::Main => self.main.is_some(),
            Window::Mini => self.mini,
            Window::Ruler => self.ruler,
            Window::Loupe => self.session.loupe().is_some(),
        }
    }

    /// Whether the app is shutting down (the session asked to quit).
    pub fn quitting(&self) -> bool {
        self.quitting
    }

    /// Closes a window, as its close button does. Closing the loupe cancels the pick. When it
    /// was the last window, the next frame quits.
    pub fn close(&mut self, window: Window) {
        match window {
            Window::Main => self.main = None,
            Window::Mini => self.mini = false,
            Window::Ruler => self.ruler = false,
            Window::Loupe => {
                let _ = self.run("pick.loupe.cancel", json!({}));
            }
        }
    }

    /// Asks the main window's screen before closing it: Snap may keep it open to ask about
    /// unsaved work, then close it later (see [`Screen::take_close`]).
    pub fn close_main(&mut self) {
        let Some(tool) = self.main else {
            return;
        };
        let screen: &mut dyn Screen = match tool {
            Tool::Snap => &mut self.snap,
            _ => &mut self.pick,
        };
        let mut cx = Cx::new(&mut self.session, &mut self.dispatch, self.tokens);
        if screen.close_requested(&mut cx) {
            self.main = None;
        }
    }

    fn any_open(&self) -> bool {
        [Window::Main, Window::Mini, Window::Ruler, Window::Loupe]
            .into_iter()
            .any(|w| self.is_open(w))
    }

    fn open(&mut self, tool: Tool) {
        match tool {
            Tool::Snap | Tool::Pick => self.main = Some(tool),
            Tool::PickMini => self.mini = true,
            Tool::Ruler => self.ruler = true,
        }
    }

    fn close_tool(&mut self, tool: Tool) {
        match tool {
            Tool::Snap | Tool::Pick => {
                if self.main == Some(tool) {
                    self.close_main();
                }
            }
            Tool::PickMini => self.mini = false,
            Tool::Ruler => self.ruler = false,
        }
    }

    /// Acts on the window requests commands pushed, oldest first.
    fn apply_requests(&mut self, ctx: &egui::Context) {
        for request in self.session.take_window_requests() {
            match request {
                WindowRequest::OpenTool { tool } => {
                    self.open(tool);
                    if let Some(id) = viewport_of(tool) {
                        ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
                    }
                }
                WindowRequest::CloseTool { tool } => self.close_tool(tool),
                // eframe has no window-menu command and no handle on a child viewport's
                // winit window, so the ruler names the compositor shortcut instead.
                WindowRequest::ShowWindowMenu { .. } => {
                    self.dispatch.toast(ruler::WINDOW_MENU_HINT)
                }
                WindowRequest::Toast { message } => self.dispatch.toast(message),
            }
        }
    }

    /// Reads `app.appearance` and applies its tokens when they changed.
    fn refresh_tokens(&mut self, ctx: &egui::Context) {
        let look = self
            .dispatch
            .query(&mut self.session, "app.appearance", json!({}))
            .unwrap_or_default();
        let scheme = match look.get("style").and_then(Value::as_str) {
            Some("dark") => Scheme::Dark,
            _ => Scheme::Light,
        };
        let accent = look
            .get("accent")
            .and_then(|a| a.get("hex"))
            .and_then(Value::as_str)
            .and_then(hex_color)
            .unwrap_or(ADWAITA_BLUE);
        let tokens = Tokens::adwaita(scheme, accent);
        if self.applied != Some(tokens) {
            apply(ctx, &tokens);
            self.applied = Some(tokens);
        }
        self.tokens = tokens;
    }

    /// One frame of every window. The eframe [`ui`](eframe::App::ui) calls this with the root
    /// viewport's `Ui`; tests call it from the headless harness, where the other windows are
    /// embedded as egui windows.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.refresh_tokens(&ctx);
        if self.dispatch.pump(&mut self.session) {
            ctx.request_repaint();
        }
        self.apply_requests(&ctx);

        if !self.quitting && ctx.input(|i| i.viewport().close_requested()) {
            self.close_main();
            if self.any_open() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
        }

        self.main_window(ui, &ctx);
        self.mini_window(&ctx);
        self.ruler_window(&ctx);
        self.loupe_window(&ctx);

        self.apply_requests(&ctx);
        self.sync_root(&ctx);
        if self.overlay_host() == Some(Window::Main) {
            overlays(&mut self.dispatch, &self.tokens, false, ui);
        }
        if self.dispatch.busy().is_some() {
            ctx.request_repaint();
        }

        if !self.quitting && !self.session.quit_requested() && !self.any_open() {
            let _ = self.run("app.quit", json!({}));
        }
        if !self.quitting && self.session.quit_requested() {
            self.quitting = true;
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
    }

    /// The window that shows toasts and, outside the shell, the busy state: the main window
    /// when open, else the first open one of the mini picker, the ruler and the loupe.
    fn overlay_host(&self) -> Option<Window> {
        [Window::Main, Window::Mini, Window::Ruler, Window::Loupe]
            .into_iter()
            .find(|w| self.is_open(*w))
    }

    /// Shows or hides the root viewport to match the main window. A hidden root keeps
    /// painting, since the other windows are drawn from its frame.
    fn sync_root(&mut self, ctx: &egui::Context) {
        let want = self.main.is_some();
        if want != self.root_shown {
            self.root_shown = want;
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(want));
            if want {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
            } else {
                ctx.send_viewport_cmd_to(
                    ViewportId::ROOT,
                    ViewportCommand::RequestPaintWhileHidden,
                );
            }
        }
    }

    fn main_window(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let Some(tool) = self.main else {
            return;
        };
        let screen: &mut dyn Screen = match tool {
            Tool::Snap => &mut self.snap,
            _ => &mut self.pick,
        };
        let mut cx = Cx::new(&mut self.session, &mut self.dispatch, self.tokens);
        keys::handle(ctx, &self.keymap, screen.context(), &mut cx);
        let out = shell::show(
            ui,
            ctx.content_rect(),
            &mut cx,
            screen,
            &mut self.shell,
            &self.layout,
        );
        if out.drag {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if out.toggle_maximize {
            toggle_maximized(ctx);
        }
        if screen.take_close() {
            self.main = None;
        }
        match out.window {
            Some(WindowButton::Close) => self.close_main(),
            Some(WindowButton::Minimize) => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            Some(WindowButton::Maximize) => toggle_maximized(ctx),
            None => {}
        }
    }

    fn mini_window(&mut self, ctx: &egui::Context) {
        if !self.mini {
            return;
        }
        let host = self.overlay_host();
        let builder = ViewportBuilder::default()
            .with_title("Pick")
            .with_app_id(APP_ID)
            .with_inner_size(mini::SIZE)
            .with_resizable(false)
            .with_decorations(false);
        let closed = ctx.show_viewport_immediate(viewport(Window::Mini), builder, |ui, _| {
            let vctx = ui.ctx().clone();
            let mut cx = Cx::new(&mut self.session, &mut self.dispatch, self.tokens);
            keys::handle(&vctx, &self.keymap, Context::Pick, &mut cx);
            let rect = ui.max_rect();
            let button = mini::show(ui, rect, &mut cx, &mut self.mini_state, &self.layout);
            if host == Some(Window::Mini) {
                overlays(&mut self.dispatch, &self.tokens, true, ui);
            }
            button == Some(WindowButton::Close) || close_requested(&vctx)
        });
        if closed {
            self.close(Window::Mini);
        }
    }

    fn ruler_window(&mut self, ctx: &egui::Context) {
        if !self.ruler {
            return;
        }
        let host = self.overlay_host();
        let builder = ruler::viewport(&self.session, APP_ID);
        let closed = ctx.show_viewport_immediate(viewport(Window::Ruler), builder, |ui, _| {
            let vctx = ui.ctx().clone();
            let mut cx = Cx::new(&mut self.session, &mut self.dispatch, self.tokens);
            keys::handle(&vctx, &self.keymap, Context::Ruler, &mut cx);
            let rect = ui.max_rect();
            ruler::show(ui, rect, &mut cx);
            if host == Some(Window::Ruler) {
                overlays(&mut self.dispatch, &self.tokens, true, ui);
            }
            close_requested(&vctx)
        });
        if closed {
            self.close(Window::Ruler);
        }
    }

    fn loupe_window(&mut self, ctx: &egui::Context) {
        if self.session.loupe().is_none() {
            return;
        }
        let host = self.overlay_host();
        let builder = ViewportBuilder::default()
            .with_title("Pick color")
            .with_app_id(APP_ID)
            .with_fullscreen(true)
            .with_decorations(false);
        let closed = ctx.show_viewport_immediate(viewport(Window::Loupe), builder, |ui, _| {
            let vctx = ui.ctx().clone();
            let mut cx = Cx::new(&mut self.session, &mut self.dispatch, self.tokens);
            keys::handle(&vctx, &self.keymap, Context::Loupe, &mut cx);
            let rect = ui.max_rect();
            loupe::show(ui, rect, &mut cx);
            if host == Some(Window::Loupe) {
                overlays(&mut self.dispatch, &self.tokens, true, ui);
            }
            close_requested(&vctx)
        });
        if closed {
            self.close(Window::Loupe);
        }
    }
}

impl eframe::App for ShadeApp {
    /// Transparent, for the ruler's translucent surface. The other windows are opaque and
    /// paint their whole area.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ruler::CLEAR.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // A hidden main window still runs the frame that draws the other windows.
        if self.main.is_none() {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

/// Toasts over `ui`'s window, and a busy pill when `busy_pill` (the shell's header, which
/// shows the busy state itself, is not in this window).
fn overlays(dispatch: &mut Dispatcher, tokens: &Tokens, busy_pill: bool, ui: &mut Ui) {
    if busy_pill && let Some(label) = dispatch.busy() {
        // Drawn in place, not in an Area: a new Area stays invisible for its first frame, and
        // the busy state may only last one.
        let text = format!("{label}…");
        let g = tokens.spacing.grid;
        let top = ui.max_rect();
        let rect = egui::Rect::from_min_max(
            top.min + egui::vec2(0.0, 3.0 * g),
            egui::pos2(top.max.x, top.min.y + 3.0 * g + 12.0 * g),
        );
        let mut pill = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Center)),
        );
        egui::Frame::new()
            .fill(tokens.colors.popover_bg)
            .corner_radius(tokens.radii.window)
            .shadow(tokens.shadows.large)
            .inner_margin(2.0 * g)
            .show(&mut pill, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new());
                    ui.label(text);
                });
            });
    }
    let _ = dispatch.show_toasts(tokens, ui);
}

/// The desktop app id (Wayland) of every Shade window.
pub const APP_ID: &str = "io.github.pkkid.Shade";

/// The native options for a Shade process that starts with `tool`: the main window starts
/// hidden when the tool has its own window.
pub fn native_options(tool: Tool) -> eframe::NativeOptions {
    let main = matches!(tool, Tool::Snap | Tool::Pick);
    eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Shade")
            .with_app_id(APP_ID)
            .with_inner_size(MAIN_SIZE)
            .with_min_inner_size([360.0, 400.0])
            .with_decorations(false)
            .with_visible(main),
        ..Default::default()
    }
}

/// Runs Shade's UI over `session`, starting with `tool`'s window, until the last window
/// closes.
pub fn run(session: Session, tool: Tool) -> Result<(), eframe::Error> {
    let app = ShadeApp::new(session, tool).map_err(|e| eframe::Error::AppCreation(Box::new(e)))?;
    eframe::run_native(
        "Shade",
        native_options(tool),
        Box::new(move |_cc| Ok(Box::new(app))),
    )
}

/// The viewport of a window.
fn viewport(window: Window) -> ViewportId {
    match window {
        Window::Main => ViewportId::ROOT,
        Window::Mini => ViewportId::from_hash_of("shade-pick-mini"),
        Window::Ruler => ViewportId::from_hash_of("shade-ruler"),
        Window::Loupe => ViewportId::from_hash_of("shade-loupe"),
    }
}

/// The viewport a tool opens in.
fn viewport_of(tool: Tool) -> Option<ViewportId> {
    Some(viewport(match tool {
        Tool::Snap | Tool::Pick => Window::Main,
        Tool::PickMini => Window::Mini,
        Tool::Ruler => Window::Ruler,
    }))
}

/// Whether the compositor asked this viewport to close. Embedded viewports (the headless
/// harness) share the root's input, so they never see one.
fn close_requested(ctx: &egui::Context) -> bool {
    !ctx.embed_viewports() && ctx.input(|i| i.viewport().close_requested())
}

fn toggle_maximized(ctx: &egui::Context) {
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
}

/// `#RRGGBB` or `#RRGGBBAA`, as the engine writes hex, to a color.
pub(crate) fn hex_color(text: &str) -> Option<Color32> {
    let digits = text.strip_prefix('#')?;
    let byte = |i: usize| {
        digits
            .get(i..i + 2)
            .and_then(|s| u8::from_str_radix(s, 16).ok())
    };
    match digits.len() {
        6 => Some(Color32::from_rgb(byte(0)?, byte(2)?, byte(4)?)),
        8 => Some(Color32::from_rgba_unmultiplied(
            byte(0)?,
            byte(2)?,
            byte(4)?,
            byte(6)?,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors_parse() {
        assert_eq!(
            hex_color("#3584E4"),
            Some(Color32::from_rgb(0x35, 0x84, 0xe4))
        );
        assert_eq!(
            hex_color("#3584e480"),
            Some(Color32::from_rgba_unmultiplied(0x35, 0x84, 0xe4, 0x80))
        );
        for bad in ["3584E4", "#3584E", "#zz84E4", "#"] {
            assert_eq!(hex_color(bad), None, "{bad}");
        }
    }
}
