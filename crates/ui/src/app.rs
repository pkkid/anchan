//! [`AnchanApp`], the eframe app: it owns the [`Session`], opens and closes a window per tool,
//! applies the `app.appearance` tokens every frame, and quits when the last window closes.
//!
//! Windows:
//!
//! - **Main**: Snap or Pick, from `app.open { tool: "snap" | "pick" }`. It shows the tool in
//!   the size its mode setting names ([`Session::mode`], set by `app.mode`): the shared shell
//!   when full, the tool's mini window ([`mini`], [`crate::snap::mini`]) when mini. A swap
//!   resizes the window in place; the full size the person left is kept for the way back.
//! - **Ruler**: from `app.open { tool: "ruler" }`.
//! - **Loupe**: full screen while the session has a loupe (`pick.loupe.open`).
//! - **Select**: Snap's area selector, full screen while the session has a selection
//!   (`snap.capture` in area or screen mode).
//!
//! The loupe and the selector show the frozen desktop's pixels of the monitor their window
//! landed on ([`crate::monitor`]): the root viewport's native window names it (read in
//! [`eframe::App::ui`] as a [`Probe`]), and a child viewport is matched by its monitor's size
//! and scale.
//!
//! The root viewport is always one of these windows, never a hidden one: Wayland cannot hide
//! a window, so a hidden root would still be mapped as a stray, empty toplevel. It hosts the
//! window the process starts with, and the others get their own immediate viewports. The root
//! moves to another window ([`next_root`]) when a window that covers it opens (the loupe and
//! the selector cover everything, the main window covers the ruler: a covered root gets no
//! frames and would freeze every window) and when the window it hosts closes while others stay
//! open:
//! it is reshaped into that window, whose own viewport goes away, and the window it hosted
//! gets a viewport of its own if it is still open.
//!
//! Each frame the app runs the queued commands ([`Dispatcher::pump`]), routes keys through the
//! keymap in the focused window's context, draws every open window, then acts on the window
//! requests commands pushed ([`Session::take_window_requests`]). When no window is left it runs
//! `app.quit`, and once the session asks to quit it closes the root viewport.

use anchan_engine::{CmdError, Context, Keymap, Mode, Session, Tool, WindowRequest};
use anchan_ui_kit::tokens::ADWAITA_BLUE;
use anchan_ui_kit::widgets::{ButtonLayout, WindowButton};
use anchan_ui_kit::{Scheme, Tokens, apply};
use egui::{Color32, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId};
use serde_json::{Value, json};

use crate::dispatch::{Cx, Dispatcher, Run};
use crate::mini::{self, MiniState};
use crate::mode;
use crate::monitor::{self, Probe};
use crate::pick::PickScreen;
use crate::ruler;
use crate::screen::Screen;
use crate::shell::{self, ShellState};
use crate::snap::SnapScreen;
use crate::{grab, keys, loupe, select};

/// The main window's starting size in points.
pub const MAIN_SIZE: [f32; 2] = [1280.0, 800.0];

/// The full main window's largest size in points: in effect none. It is set, and not left
/// out, because winit on Wayland forgets the max size when a window stops being resizable
/// and puts back the fixed size when it is resizable again. Coming from a mini window shorter
/// than the full minimum, that max is below the min, and the compositor kills the connection
/// ("Invalid min/max size"). Setting it before `Resizable` (egui sends it first) avoids that.
pub const MAIN_MAX_SIZE: [f32; 2] = [16384.0, 16384.0];

/// The desktop app id (Wayland) of every Anchan window.
pub const APP_ID: &str = "io.github.pkkid.Anchan";

/// An Anchan window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Window {
    /// The main window: Snap or Pick, full or mini.
    Main,
    /// The ruler.
    Ruler,
    /// The eyedropper's loupe.
    Loupe,
    /// Snap's area selector.
    Select,
}

impl Window {
    /// Every window, in the order the root viewport prefers them when it takes one over.
    pub const ALL: [Window; 4] = [Window::Main, Window::Ruler, Window::Loupe, Window::Select];

    /// The window a tool opens in.
    pub fn of(tool: Tool) -> Window {
        match tool {
            Tool::Snap | Tool::Pick => Window::Main,
            Tool::Ruler => Window::Ruler,
        }
    }
}

/// The window the root viewport hosts next: a full-screen capture window (the loupe, the area
/// selector) while one is open, else the main window whenever it is open, else `current`
/// while it is open, else the first open window of [`Window::ALL`]. `None` when no window is
/// open (the app is about to quit).
///
/// The order follows what covers what. The other windows are immediate viewports drawn from
/// the root's frame, and a Wayland compositor stops giving frames to a window that is fully
/// covered, so the root must be the window on top: a capture window covers the whole monitor,
/// and the main window covers the ruler. A covered root freezes every window with it.
pub fn next_root(current: Window, open: impl Fn(Window) -> bool) -> Option<Window> {
    for window in [Window::Loupe, Window::Select, Window::Main] {
        if open(window) {
            return Some(window);
        }
    }
    if open(current) {
        return Some(current);
    }
    Window::ALL.into_iter().find(|w| open(*w))
}

/// The Anchan app.
pub struct AnchanApp {
    session: Session,
    dispatch: Dispatcher,
    keymap: Keymap,
    tokens: Tokens,
    applied: Option<Tokens>,
    /// The screen the main window shows, or `None` when it is closed.
    main: Option<Tool>,
    /// The size the main window showed last frame, to tell a swap.
    main_mode: Option<Mode>,
    /// The main window's full size, kept while it is mini. `None` is [`MAIN_SIZE`].
    full_size: Option<Vec2>,
    ruler: bool,
    pick: PickScreen,
    snap: SnapScreen,
    shell: ShellState,
    mini_state: MiniState,
    layout: ButtonLayout,
    quitting: bool,
    /// The window the root viewport hosts.
    root: Window,
    /// What the root viewport was last asked to be, to send it only what changed. `None`
    /// until the first frame (or [`AnchanApp::native_options`]).
    root_builder: Option<ViewportBuilder>,
    /// The windows are embedded in one context (the headless harness): only the main window
    /// draws straight into the root `Ui`, as egui embeds the others as windows.
    embedded: bool,
    /// The root moved to another window and still has to take its size.
    reshape: Option<Reshape>,
    /// The size the ruler's window opened at, in points, while it is open. Its builder keeps
    /// it: the ruler sizes its window itself ([`ruler::size_sync`]), and a builder size that
    /// followed `ruler.length` would be sent again by eframe with every saved length, fighting
    /// a resize drag.
    ruler_size: Option<Vec2>,
    /// What the windowing system said about monitors, for the loupe and the selector.
    probe: Probe,
    /// The capture window already moved to a monitor (a tie in [`monitor::find`]).
    forced: Option<Window>,
    /// Frames a capture window has waited to learn its monitor.
    waiting: u32,
}

/// How many frames a capture window waits to learn its monitor before it is moved to the
/// first one, where the map is known.
const MONITOR_PATIENCE: u32 = 60;

impl AnchanApp {
    /// An app over `session` with `tool`'s window open. It attaches to the session as its
    /// window, so `Window` commands work.
    pub fn new(mut session: Session, tool: Tool) -> Result<AnchanApp, CmdError> {
        let keymap = Keymap::builtin()?;
        session.set_has_window(true);
        let mut app = AnchanApp {
            session,
            dispatch: Dispatcher::new(),
            keymap,
            tokens: Tokens::adwaita(Scheme::Light, ADWAITA_BLUE),
            applied: None,
            main: None,
            main_mode: None,
            full_size: None,
            ruler: false,
            pick: PickScreen::default(),
            snap: SnapScreen::default(),
            shell: ShellState::default(),
            mini_state: MiniState::default(),
            layout: ButtonLayout::gnome_default(),
            quitting: false,
            root: Window::of(tool),
            root_builder: None,
            embedded: false,
            reshape: None,
            ruler_size: None,
            probe: Probe::default(),
            forced: None,
            waiting: 0,
        };
        app.open(tool);
        Ok(app)
    }

    /// Sets the window button layout (GNOME's `button-layout`).
    pub fn set_button_layout(&mut self, layout: ButtonLayout) {
        self.layout = layout;
    }

    /// Sets what the windowing system says about monitors: the root window's monitor and the
    /// monitors' order. [`eframe::App::ui`] reads it from winit while a capture window is
    /// open; tests set it directly.
    pub fn set_monitor_probe(&mut self, probe: Probe) {
        self.probe = probe;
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

    /// The window the root viewport hosts (see [`next_root`]).
    pub fn root_window(&self) -> Window {
        self.root
    }

    /// What the root viewport was last asked to be: the builder of the window it hosts.
    /// `None` before the first frame.
    pub fn root_viewport(&self) -> Option<&ViewportBuilder> {
        self.root_builder.as_ref()
    }

    /// The native options for running this app: the root viewport starts as the window the
    /// root hosts (the one the process starts with), so no other window is ever mapped.
    pub fn native_options(&mut self) -> eframe::NativeOptions {
        let _ = self.pick_root();
        // eframe sets up the renderer's transparency once, from this builder, for every
        // window: the ruler is translucent whether it starts as the root, takes it over later
        // or has its own viewport.
        let builder = self.builder(self.root).with_transparent(true);
        self.root_builder = Some(builder.clone());
        eframe::NativeOptions {
            viewport: builder,
            ..Default::default()
        }
    }

    /// Whether a window is open.
    pub fn is_open(&self, window: Window) -> bool {
        match window {
            Window::Main => self.main.is_some(),
            Window::Ruler => self.ruler,
            Window::Loupe => self.session.loupe().is_some(),
            Window::Select => self.session.selection().is_some(),
        }
    }

    /// Whether the app is shutting down (the session asked to quit).
    pub fn quitting(&self) -> bool {
        self.quitting
    }

    /// Closes a window, as its close button does. Closing the loupe cancels the pick, and
    /// closing the selector the capture. When it was the last window, the next frame quits.
    pub fn close(&mut self, window: Window) {
        match window {
            Window::Main => self.main = None,
            Window::Ruler => self.ruler = false,
            Window::Loupe => {
                let _ = self.run("pick.loupe.cancel", json!({}));
            }
            Window::Select => {
                let _ = self.run("snap.select.cancel", json!({}));
            }
        }
    }

    /// Asks the main window's screen before closing it: Snap may keep it open to ask about
    /// unsaved work, then close it later (see [`Screen::take_close`]).
    pub fn close_main(&mut self) {
        let Some(tool) = self.main else {
            return;
        };
        let screen = screen_of(tool, &mut self.snap, &mut self.pick);
        let mut cx = Cx::new(&mut self.session, &mut self.dispatch, self.tokens);
        if screen.close_requested(&mut cx) {
            self.main = None;
        }
    }

    /// Whether any window is open. A launch that opened none starts no UI.
    pub fn has_open_window(&self) -> bool {
        Window::ALL.into_iter().any(|w| self.is_open(w))
    }

    /// Closes `window` as its close button would: the main window asks its screen first.
    fn close_window(&mut self, window: Window) {
        match window {
            Window::Main => self.close_main(),
            other => self.close(other),
        }
    }

    /// Moves the root to the window [`next_root`] picks. Returns the window it hosted before
    /// when it moved.
    fn pick_root(&mut self) -> Option<Window> {
        match next_root(self.root, |w| self.is_open(w)) {
            Some(next) if next != self.root => Some(std::mem::replace(&mut self.root, next)),
            _ => None,
        }
    }

    fn open(&mut self, tool: Tool) {
        match tool {
            Tool::Snap | Tool::Pick => self.main = Some(tool),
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
            Tool::Ruler => self.ruler = false,
        }
    }

    /// Acts on the window requests commands pushed, oldest first.
    fn apply_requests(&mut self, ctx: &egui::Context) {
        for request in self.session.take_window_requests() {
            match request {
                WindowRequest::OpenTool { tool } => {
                    self.open(tool);
                    let id = self.viewport(Window::of(tool));
                    ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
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

    /// Reads `app.appearance` and applies its tokens when they changed. Returns whether they did.
    fn refresh_tokens(&mut self, ctx: &egui::Context) -> bool {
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
        let changed = self.applied != Some(tokens);
        if changed {
            apply(ctx, &tokens);
            self.applied = Some(tokens);
        }
        self.tokens = tokens;
        changed
    }

    /// One frame of every window. The eframe [`ui`](eframe::App::ui) calls this with the root
    /// viewport's `Ui`; tests call it from the headless harness, where the other windows are
    /// embedded as egui windows.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.embedded = ctx.embed_viewports();
        if self.refresh_tokens(&ctx) {
            // The root `Ui` was made before the new style: without it, Anchan's named text
            // styles (`label_style`) are missing this frame and resolving one panics.
            ui.set_style(ctx.global_style());
        }
        if self.dispatch.pump(&mut self.session) {
            ctx.request_repaint();
        }
        self.apply_requests(&ctx);

        // The compositor asked the root to close: that closes the window it hosts. The root
        // stays while another window is open, and takes that one over.
        if !self.quitting && ctx.input(|i| i.viewport().close_requested()) {
            self.close_window(self.root);
            if self.has_open_window() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
        }

        if self.forced.is_some_and(|w| !self.is_open(w)) {
            self.forced = None;
        }
        if !self.is_open(Window::Loupe) && !self.is_open(Window::Select) {
            self.waiting = 0;
        }
        self.ruler_size = match self.ruler_size {
            Some(size) if self.ruler => Some(size),
            _ if self.ruler => self.builder(Window::Ruler).inner_size,
            _ => None,
        };
        self.follow_mode(&ctx);
        self.sync_root(&ctx);
        let first = Window::ALL.into_iter().filter(|w| self.in_root(*w));
        let rest = Window::ALL.into_iter().filter(|w| !self.in_root(*w));
        for window in first.chain(rest).collect::<Vec<_>>() {
            self.show_window(window, ui);
        }

        self.apply_requests(&ctx);
        if next_root(self.root, |w| self.is_open(w)).is_some_and(|w| w != self.root) {
            // The root moves next frame: do it now, not after a wait.
            ctx.request_repaint();
        }
        if self.dispatch.busy().is_some() {
            ctx.request_repaint();
        }

        if !self.quitting && !self.session.quit_requested() && !self.has_open_window() {
            let _ = self.run("app.quit", json!({}));
        }
        if !self.quitting && self.session.quit_requested() {
            self.quitting = true;
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
    }

    /// The size the main window shows its tool in, while it is open.
    pub fn main_mode(&self) -> Option<Mode> {
        self.main.map(|tool| self.session.mode(tool))
    }

    /// Notices a swap of the main window's size. Going mini keeps the full size the person
    /// left (none when maximized, which the swap ends) for the way back; the builder
    /// ([`Self::builder`]) then asks for the new size.
    fn follow_mode(&mut self, ctx: &egui::Context) {
        let mode = self.main_mode();
        if mode == self.main_mode {
            return;
        }
        let was = std::mem::replace(&mut self.main_mode, mode);
        if was == Some(Mode::Full) && mode == Some(Mode::Mini) && !self.embedded {
            let id = self.viewport(Window::Main);
            let info = ctx
                .input(|i| i.raw.viewports.get(&id).cloned())
                .unwrap_or_default();
            if info.maximized == Some(true) || info.fullscreen == Some(true) {
                ctx.send_viewport_cmd_to(id, ViewportCommand::Fullscreen(false));
                ctx.send_viewport_cmd_to(id, ViewportCommand::Maximized(false));
            } else if let Some(rect) = info.inner_rect {
                self.full_size = Some(rect.size());
            }
        }
        ctx.request_repaint();
    }

    /// Asks for the ruler's background blur on the root viewport's native `window` (the eframe
    /// [`Frame`](eframe::Frame)): over the ruler's shape while the root hosts the ruler, none
    /// once it hosts another window. Only the root has a native handle, so a ruler in a child
    /// viewport is not blurred ([`ruler::blur::note`] says so). The engine asks the platform
    /// only when this changes.
    pub fn sync_blur(&mut self, ctx: &egui::Context, window: &dyn anchan_engine::NativeWindow) {
        let ruler_open = self.is_open(Window::Ruler);
        if !ruler_open && !self.session.ruler_blur().on() {
            return;
        }
        let hosted = ruler_open && self.root == Window::Ruler;
        // The ruler's own rect, not the window's: the window is bigger while its menu is open.
        // (The harness embeds the ruler in a window of its own, so it uses the whole root.)
        let shape = hosted.then(|| {
            let drawn = ruler::drawn_rect(ctx).filter(|_| self.in_root(Window::Ruler));
            ruler::blur::shape(ctx, drawn.unwrap_or_else(|| ctx.content_rect()))
        });
        self.session.hold_ruler_blur(hosted && ruler::moving(ctx));
        self.session.sync_ruler_blur(window, shape);
    }

    /// The window that shows toasts and, outside the shell, the busy state: the first open
    /// window of [`Window::ALL`], so the main window whenever it is open.
    fn overlay_host(&self) -> Option<Window> {
        Window::ALL.into_iter().find(|w| self.is_open(*w))
    }

    /// Keeps the root viewport in step with the window it hosts. When the root moves to another
    /// window, it takes that one over: it gets its title, size and flags, and its size and
    /// place on screen when the compositor told us them. Otherwise only what
    /// the hosted window's builder changed is sent, as egui does for every other viewport.
    fn sync_root(&mut self, ctx: &egui::Context) {
        let moved = self.pick_root();
        let builder = self.builder(self.root);
        let Some(current) = self.root_builder.as_mut() else {
            // The first frame of a root made from these options (the harness, or a caller
            // that built its own): nothing to change.
            self.root_builder = Some(builder);
            return;
        };
        if moved.is_some() {
            forget_size_limits(current);
        }
        let (mut commands, _recreate) = current.patch(builder.clone());
        if moved.is_some() {
            let from = self.viewport_when_not_root(self.root);
            let (more, size) = take_over(ctx, from, &builder);
            commands.extend(more);
            self.reshape = size.map(|size| Reshape { size, frames: 0 });
        }
        if self.embedded {
            // The harness's root is its own screen, not the window the root hosts.
            self.reshape = None;
            return;
        }
        for command in commands {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, command);
        }
        self.finish_reshape(ctx, moved);
    }

    /// Gives the root the size of the window it took over, once the compositor has it out of
    /// the maximized or full screen state. Until then the ruler does not take the sizes it
    /// sees for a resize drag (it saves those as its length).
    fn finish_reshape(&mut self, ctx: &egui::Context, moved: Option<Window>) {
        let ruler = self.root == Window::Ruler || moved == Some(Window::Ruler);
        let Some(mut reshape) = self.reshape else {
            if ruler && moved.is_some() {
                ruler::forget_size(ctx);
            }
            return;
        };
        if self.root == Window::Ruler {
            ruler::forget_size(ctx);
        }
        let held = ctx.input(|i| {
            let info = i.viewport();
            info.maximized == Some(true) || info.fullscreen == Some(true)
        });
        if held && reshape.frames < Reshape::PATIENCE {
            reshape.frames += 1;
            self.reshape = Some(reshape);
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            return;
        }
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::InnerSize(reshape.size));
        self.reshape = None;
    }

    /// The builder of `window`'s viewport. Every field another window sets is set here too,
    /// so the root can be reshaped from any window into any other.
    fn builder(&self, window: Window) -> ViewportBuilder {
        let base = match window {
            Window::Main => match self.main.filter(|_| self.main_mode() == Some(Mode::Mini)) {
                Some(tool) => ViewportBuilder::default()
                    .with_title(if tool == Tool::Snap { "Snap" } else { "Pick" })
                    .with_inner_size(mode::mini_size(tool))
                    .with_min_inner_size(mode::mini_size(tool))
                    .with_max_inner_size(mode::mini_size(tool))
                    .with_resizable(false)
                    .with_transparent(true),
                None => ViewportBuilder::default()
                    .with_title("Anchan")
                    .with_inner_size(self.full_size.unwrap_or(Vec2::from(MAIN_SIZE)))
                    .with_min_inner_size([360.0, 400.0])
                    .with_max_inner_size(MAIN_MAX_SIZE)
                    .with_resizable(true)
                    .with_transparent(true),
            },
            Window::Ruler => {
                let mut builder = ruler::viewport(&self.session, APP_ID);
                if let Some(size) = self.ruler_size {
                    builder.inner_size = Some(size);
                }
                builder
            }
            // Transparent: only the magnifier and its pills are drawn over the live desktop.
            Window::Loupe => ViewportBuilder::default()
                .with_title("Pick color")
                .with_resizable(false)
                .with_transparent(true),
            Window::Select => ViewportBuilder::default()
                .with_title("Select area")
                .with_resizable(false)
                .with_transparent(true),
        };
        let on_top = window == Window::Main
            && self.main == Some(Tool::Pick)
            && self.main_mode() == Some(Mode::Mini)
            && self.mini_state.on_top
            && !self.mini_state.level_ignored;
        base.with_app_id(APP_ID)
            .with_decorations(false)
            .with_fullscreen(matches!(window, Window::Loupe | Window::Select))
            .with_window_level(if on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            })
    }

    /// Draws `window` if it is open: in the root viewport's `ui` when the root hosts it, else
    /// in its own immediate viewport.
    fn show_window(&mut self, window: Window, ui: &mut Ui) {
        if !self.is_open(window) {
            return;
        }
        if self.in_root(window) {
            let rect = ui.ctx().content_rect();
            self.draw(window, ui, rect);
            return;
        }
        if !self.embedded && matches!(self.root, Window::Loupe | Window::Select) {
            // A full-screen capture window hosts the root: the others step aside until it
            // closes. A window of their own would map above it and cover the screen it shows.
            return;
        }
        let builder = self.builder(window);
        let id = self.viewport(window);
        let closed = ui.ctx().show_viewport_immediate(id, builder, |ui, _| {
            let rect = ui.max_rect();
            self.draw(window, ui, rect);
            close_requested(ui.ctx())
        });
        if closed {
            self.close_window(window);
        }
    }

    /// Draws `window` over `rect` of `ui`, whichever viewport that is. The main window acts
    /// on its own window buttons; the others have none.
    fn draw(&mut self, window: Window, ui: &mut Ui, rect: egui::Rect) {
        let ctx = ui.ctx().clone();
        let host = self.overlay_host();
        if window == Window::Main {
            self.main_window(ui, &ctx, rect);
        } else {
            let area = self.capture_area(window, &ctx);
            let mut cx = Cx::new(&mut self.session, &mut self.dispatch, self.tokens);
            let keys = match window {
                // The open menu has the keys: Esc closes it, not the ruler.
                Window::Ruler if ruler::menu::is_open(&ctx) => None,
                Window::Ruler => Some(Context::Ruler),
                Window::Loupe => Some(Context::Loupe),
                Window::Select => Some(Context::Select),
                Window::Main => None,
            };
            if let Some(context) = keys {
                keys::handle(&ctx, &self.keymap, context, &mut cx);
            }
            match window {
                Window::Ruler => ruler::show(ui, rect, &mut cx),
                Window::Loupe => loupe::show(ui, rect, &mut cx, area),
                Window::Select => select::show(ui, rect, &mut cx, area),
                Window::Main => {}
            }
        }
        if host == Some(window) {
            // The shell's header shows the busy state itself; a mini window has no room.
            let in_shell = window == Window::Main && self.main_mode() == Some(Mode::Full);
            overlays(&mut self.dispatch, &self.tokens, !in_shell, ui);
        }
    }

    /// Draws the main window, the shell or the tool's mini window, and acts on what it
    /// reports: keys, the header grab, the window buttons and a close the screen held back.
    fn main_window(&mut self, ui: &mut Ui, ctx: &egui::Context, rect: egui::Rect) {
        let Some(tool) = self.main else {
            return;
        };
        let mini = self.session.mode(tool) == Mode::Mini;
        let screen = screen_of(tool, &mut self.snap, &mut self.pick);
        let mut cx = Cx::new(&mut self.session, &mut self.dispatch, self.tokens);
        keys::handle(ctx, &self.keymap, screen.context(), &mut cx);
        let out = match tool {
            _ if !mini => shell::show(ui, rect, &mut cx, screen, &mut self.shell, &self.layout),
            Tool::Snap => crate::snap::mini::show(ui, rect, &mut cx, &mut self.snap, &self.layout),
            _ => mini::show(ui, rect, &mut cx, &mut self.mini_state, &self.layout),
        };
        let screen = screen_of(tool, &mut self.snap, &mut self.pick);
        // Through `grab`: a move on a window that does not have the focus yet waits for it.
        let start = out
            .resize
            .map(grab::Kind::Resize)
            .or(out.drag.then_some(grab::Kind::Move));
        grab::drive(ctx, egui::Id::unique("anchan-main-grab"), start);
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

    /// Whether `window` draws straight into the root viewport's `Ui`: the window the root
    /// hosts, or in the harness, the main window.
    fn in_root(&self, window: Window) -> bool {
        if self.embedded {
            window == Window::Main
        } else {
            window == self.root
        }
    }

    /// The viewport `window` is drawn in.
    fn viewport(&self, window: Window) -> ViewportId {
        if self.in_root(window) {
            ViewportId::ROOT
        } else {
            self.viewport_when_not_root(window)
        }
    }

    /// The viewport `window` has when the root does not host it.
    fn viewport_when_not_root(&self, window: Window) -> ViewportId {
        ViewportId::from_hash_of(match window {
            Window::Main => "anchan-main",
            Window::Ruler => "anchan-ruler",
            Window::Loupe => "anchan-loupe",
            Window::Select => "anchan-select",
        })
    }

    /// The frozen desktop's pixels a capture window (`ctx` is its viewport) shows: those of
    /// the monitor it is on, found as [`monitor::find`] says, or `None` while that is not
    /// known. A tie moves the window to the chosen monitor once, and a window that cannot
    /// tell after [`MONITOR_PATIENCE`] frames is moved to the first monitor.
    fn capture_area(
        &mut self,
        window: Window,
        ctx: &egui::Context,
    ) -> Option<anchan_core::PixelRect> {
        let (layout, width, height) = match window {
            Window::Loupe => self
                .session
                .loupe()
                .map(|l| (l.monitors().clone(), l.image().width(), l.image().height())),
            Window::Select => self
                .session
                .selection()
                .map(|s| (s.monitors().clone(), s.image().width(), s.image().height())),
            _ => None,
        }?;
        let is_root = !self.embedded && self.in_root(window);
        let seen = if self.embedded {
            None
        } else {
            ctx.input(|i| {
                let info = i.viewport();
                info.monitor_size.zip(info.native_pixels_per_point)
            })
        };
        let mut found = monitor::find(&layout, &self.probe, is_root, seen);
        if found.is_none() && layout.len() > 1 {
            self.waiting += 1;
            if self.waiting > MONITOR_PATIENCE {
                found = Some(monitor::forced(&layout, &self.probe, 0));
            }
        }
        if let Some(index) = found.and_then(|f| f.force)
            && self.forced != Some(window)
        {
            ctx.send_viewport_cmd(ViewportCommand::SetMonitor(index));
            self.forced = Some(window);
        }
        monitor::area(&layout, width, height, found)
    }
}

/// How the root is reshaped into a window that had its own viewport `from`: the commands to
/// send now (its maximized state, its place when known, focus) and the size to give it once
/// the root is no longer maximized or full screen (a compositor ignores a size until then).
/// [`ViewportBuilder::patch`] only sends what the builders differ in, which misses a window
/// the person resized or maximized. Wayland gives no place and no size for a window, so there
/// the builder's size is used.
fn take_over(
    ctx: &egui::Context,
    from: ViewportId,
    builder: &ViewportBuilder,
) -> (Vec<ViewportCommand>, Option<Vec2>) {
    let info = ctx
        .input(|i| i.raw.viewports.get(&from).cloned())
        .unwrap_or_default();
    let maximized = info.maximized.unwrap_or(false);
    // Only a change: an unmaximize the root does not need makes GNOME forget where the window
    // was, so a window back from full screen lands in the corner.
    let root_maximized = ctx.input(|i| {
        i.raw
            .viewports
            .get(&ViewportId::ROOT)
            .and_then(|v| v.maximized)
            .unwrap_or(false)
    });
    let mut commands = Vec::new();
    if maximized != root_maximized {
        commands.push(ViewportCommand::Maximized(maximized));
    }
    let mut size = None;
    if builder.fullscreen != Some(true) && !maximized {
        size = info.inner_rect.map(|r| r.size()).or(builder.inner_size);
        if let Some(outer) = info.outer_rect {
            commands.push(ViewportCommand::OuterPosition(outer.min));
        }
    }
    commands.push(ViewportCommand::Focus);
    (commands, size)
}

/// Forgets the size limits and resizability the root was last given, so the next
/// [`ViewportBuilder::patch`] sends the new window's again: its min and max size, then
/// `Resizable`. On Wayland, winit makes a window that stops being resizable keep its current
/// size by overwriting its stored min and max with it, and puts those back when it is
/// resizable again. Without this, the main window back from a full-screen capture window (not
/// resizable) kept the size it had before the capture as both its min and max, since its own
/// limits had not changed and were not sent.
fn forget_size_limits(builder: &mut ViewportBuilder) {
    builder.min_inner_size = None;
    builder.max_inner_size = None;
    builder.resizable = None;
}

/// The size the root still has to take after it moved to another window, sent once the
/// compositor has it out of the maximized or full screen state.
#[derive(Debug, Clone, Copy)]
struct Reshape {
    size: Vec2,
    /// Frames waited so far. After [`Reshape::PATIENCE`] the size is sent anyway.
    frames: u32,
}

impl Reshape {
    const PATIENCE: u32 = 120;
}

impl eframe::App for AnchanApp {
    /// Transparent, for the ruler's translucent surface, the rounded corners of the main
    /// window, and the loupe, which draws only its magnifier over the
    /// live desktop.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ruler::CLEAR.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.mini_state.level_ignored = is_wayland(frame);
        if (self.is_open(Window::Loupe) || self.is_open(Window::Select))
            && let Some(window) = frame.winit_window()
        {
            self.probe = Probe {
                root: window.current_monitor().and_then(|m| m.name()),
                order: window
                    .available_monitors()
                    .map(|m| m.name().unwrap_or_default())
                    .collect(),
            };
        }
        self.frame(ui);
        let ctx = ui.ctx().clone();
        self.sync_blur(&ctx, frame);
    }
}

/// Whether the root window is a Wayland surface, where the compositor decides the window level
/// itself (GNOME ignores Always on Top from a client).
fn is_wayland(frame: &eframe::Frame) -> bool {
    use anchan_engine::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    frame
        .window_handle()
        .is_ok_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)))
}

/// The main window's screen for `tool`.
fn screen_of<'a>(
    tool: Tool,
    snap: &'a mut SnapScreen,
    pick: &'a mut PickScreen,
) -> &'a mut dyn Screen {
    match tool {
        Tool::Snap => snap,
        _ => pick,
    }
}

/// Toasts over `ui`'s window, and a busy pill when `busy_pill` (the shell's header, which
/// shows the busy state itself, is not in this window).
fn overlays(dispatch: &mut Dispatcher, tokens: &Tokens, busy_pill: bool, ui: &mut Ui) {
    if busy_pill && let Some(label) = dispatch.busy_shown() {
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

/// Runs Anchan's UI over `session`, starting with `tool`'s window, until the last window
/// closes.
pub fn run(session: Session, tool: Tool) -> Result<(), eframe::Error> {
    let mut app =
        AnchanApp::new(session, tool).map_err(|e| eframe::Error::AppCreation(Box::new(e)))?;
    let options = app.native_options();
    eframe::run_native("Anchan", options, Box::new(move |_cc| Ok(Box::new(app))))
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

    /// The commands that move the root from the window `current` was made for to `to`, as
    /// `sync_root` makes them.
    fn move_root(current: &mut ViewportBuilder, to: ViewportBuilder) -> Vec<ViewportCommand> {
        forget_size_limits(current);
        current.patch(to).0
    }

    #[test]
    fn the_main_window_back_from_a_capture_gets_its_size_limits_again() {
        // winit on Wayland pins a window that stops being resizable to its current size, so
        // the main window must send its own limits again on the way back.
        let main = ViewportBuilder::default()
            .with_min_inner_size([360.0, 400.0])
            .with_max_inner_size(MAIN_MAX_SIZE)
            .with_resizable(true);
        let select = ViewportBuilder::default()
            .with_resizable(false)
            .with_fullscreen(true);
        let mut current = main.clone();
        let out = move_root(&mut current, select);
        assert!(out.contains(&ViewportCommand::Resizable(false)), "{out:?}");
        let back = move_root(&mut current, main);
        let at = |c: &ViewportCommand| back.iter().position(|b| b == c);
        let min = at(&ViewportCommand::MinInnerSize(Vec2::new(360.0, 400.0)));
        let max = at(&ViewportCommand::MaxInnerSize(Vec2::from(MAIN_MAX_SIZE)));
        let resizable = at(&ViewportCommand::Resizable(true));
        assert!(
            min.is_some() && max.is_some() && resizable.is_some(),
            "{back:?}"
        );
        assert!(max < resizable, "the limits go before Resizable: {back:?}");
    }

    #[test]
    fn taking_over_unmaximizes_the_root_only_when_it_is_maximized() {
        // A needless unmaximize makes GNOME forget where the window was.
        let ctx = egui::Context::default();
        let from = ViewportId::from_hash_of("anchan-test");
        let mini = ViewportBuilder::default().with_inner_size(mini::SIZE);
        let mut raw = egui::RawInput::default();
        let maximized = egui::ViewportInfo {
            maximized: Some(true),
            ..Default::default()
        };
        raw.viewports.insert(ViewportId::ROOT, maximized);
        ctx.begin_pass(raw);
        let (commands, _) = take_over(&ctx, from, &mini);
        ctx.end_pass().textures_delta.clear();
        assert_eq!(
            commands,
            vec![ViewportCommand::Maximized(false), ViewportCommand::Focus]
        );
    }

    #[test]
    fn taking_over_a_window_sizes_and_focuses_the_root() {
        let ctx = egui::Context::default();
        let from = ViewportId::from_hash_of("anchan-test");
        let mini = ViewportBuilder::default().with_inner_size(mini::SIZE);
        // A window the compositor told us nothing about (Wayland gives no position): its
        // builder size, and no place.
        assert_eq!(
            take_over(&ctx, from, &mini),
            (vec![ViewportCommand::Focus], Some(mini::SIZE))
        );
        // A full-screen window (the loupe) gets no size.
        let loupe = ViewportBuilder::default().with_fullscreen(true);
        assert_eq!(
            take_over(&ctx, from, &loupe),
            (vec![ViewportCommand::Focus], None)
        );
    }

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
