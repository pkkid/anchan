//! The Snap screen in the shared shell (docs/ux-guidelines.md §7 Snap).
//!
//! With no image it shows the [`start`] screen: the capture cards and options on the stage and
//! the defaults for new screenshots in the inspector, with no tools and no tab row. Once a
//! document is open it is the editor: "New capture" and "Open" in the header, the Copy split
//! button slot, the tools (a grid atop the inspector), and the Style, Frame and Layers tabs.
//!
//! Each editor slot is one module:
//!
//! | Module | Called as | Area it gets |
//! |---|---|---|
//! | [`stage`] | `stage::show(ui, cx, &mut view)` | The stage (margins applied), with an image |
//! | [`overlay`] | `overlay::input` / `overlay::show(ui, cx, &mut view)` | The same stage: canvas input before [`stage`], handles after it |
//! | [`style`] | `style::show(ui, cx)` | The inspector's scroll area, Style tab |
//! | [`looks`] | `looks::show(ui, cx)` | The inspector's scroll area, Frame tab: the Looks, on top |
//! | [`frame`] | `frame::show(ui, cx)` | The Frame tab, under [`looks`] |
//! | [`layers`] | `layers::show(ui, cx)` | The inspector's scroll area, Layers tab |
//! | [`export`] | `export::header(ui, cx, &mut export)` | The header's end (right to left): Copy split button |
//! | [`close`] | `close::show(ui, cx, &mut close)` | The stage, every frame: the "Keep this screenshot?" dialog |
//!
//! [`controls`] has the captions, slider and color row the Style and Frame tabs share, and
//! [`mini`] is Snap's mini window (`snap.mode` mini), drawn by the app in place of the shell.

pub mod close;
pub mod controls;
pub mod export;
pub mod frame;
pub mod layers;
pub mod looks;
pub mod mini;
pub mod overlay;
pub mod stage;
pub mod start;
pub mod style;

use anchan_engine::{Context, Tool};
use anchan_ui_kit::widgets::{Button, Icon};
use egui::Ui;
use serde_json::{Value, json};

use crate::dispatch::{Cx, Run, Ticket};
use crate::screen::{RailItem, Screen};

/// The inspector tabs of the editor, in order. The start screen has none.
pub const TABS: &[&str] = &["Style", "Frame", "Layers"];
/// The Style tab's index in [`TABS`].
pub const STYLE_TAB: usize = 0;
/// The Frame tab's index in [`TABS`].
pub const FRAME_TAB: usize = 1;
/// The Layers tab's index in [`TABS`].
pub const LAYERS_TAB: usize = 2;

/// One Snap tool: its `snap.tool` value, name, icon and key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RailTool {
    /// The `snap.tool.set` value.
    pub id: &'static str,
    /// The accessible name and tooltip.
    pub name: &'static str,
    /// The key that picks it while the canvas has focus (docs/ux-guidelines.md §6).
    pub key: &'static str,
    /// The tool button's icon, also the Layers tile of its annotations.
    pub icon: Icon,
}

/// The tools, in order: the inspector's grid row by row, or the floating rail (narrow window)
/// top to bottom, where the utility tools (crop, eyedropper) follow a separator.
pub const RAIL: [RailTool; 12] = [
    RailTool {
        id: "select",
        name: "Select",
        key: "V",
        icon: Icon::Select,
    },
    RailTool {
        id: "pen",
        name: "Pen",
        key: "P",
        icon: Icon::Pen,
    },
    RailTool {
        id: "highlighter",
        name: "Highlighter",
        key: "H",
        icon: Icon::Highlighter,
    },
    RailTool {
        id: "line",
        name: "Line",
        key: "L",
        icon: Icon::Line,
    },
    RailTool {
        id: "arrow",
        name: "Arrow",
        key: "A",
        icon: Icon::Arrow,
    },
    RailTool {
        id: "rect",
        name: "Rectangle",
        key: "R",
        icon: Icon::Rectangle,
    },
    RailTool {
        id: "oval",
        name: "Oval",
        key: "O",
        icon: Icon::Oval,
    },
    RailTool {
        id: "text",
        name: "Text",
        key: "T",
        icon: Icon::Text,
    },
    RailTool {
        id: "number",
        name: "Number",
        key: "N",
        icon: Icon::Number,
    },
    RailTool {
        id: "hide",
        name: "Hide",
        key: "B",
        icon: Icon::Hide,
    },
    RailTool {
        id: "crop",
        name: "Crop",
        key: "C",
        icon: Icon::Crop,
    },
    RailTool {
        id: "eyedropper",
        name: "Eyedropper",
        key: "I",
        icon: Icon::Eyedropper,
    },
];

/// The first utility tool in [`RAIL`]; a separator sits above it.
const FIRST_UTILITY: &str = "crop";

/// The Snap screen.
#[derive(Debug, Default)]
pub struct SnapScreen {
    /// A document is open: refreshed at the start of every frame (in `header_start`, the first
    /// slot the shell fills), and read by `tabs` and `rail`.
    editing: bool,
    /// The start screen's view state (mode, delay, pointer, a capture in flight).
    pub start: start::StartState,
    /// The stage's view state, shared by [`stage`] and [`overlay`].
    pub view: stage::StageView,
    /// The Copy split button's popover state.
    pub export: export::ExportState,
    /// The close dialog's state.
    pub close: close::CloseState,
    /// The mini window's preview.
    pub thumb: mini::Thumb,
    /// An `app.choose_file` for "Open" in flight.
    opening: Option<Ticket>,
    /// A Select tool click or drag on the stage ended with something selected: the inspector
    /// shows Style in place of Frame (Layers stays, its rows highlight the same selection).
    picked: bool,
}

impl SnapScreen {
    /// Runs "Open": the file chooser, then `snap.open` on the chosen file (see [`Self::poll`]).
    pub fn open(&mut self, cx: &mut Cx) {
        if self.opening.is_some() {
            return;
        }
        match cx.run("app.choose_file", open_dialog()) {
            Run::Started(ticket) => self.opening = Some(ticket),
            Run::Done(v) => open_chosen(cx, &v),
            Run::Failed(_) => {}
        }
    }

    /// Collects the results of queued commands: the chosen file of "Open" and a capture.
    pub(crate) fn poll(&mut self, ui: &Ui, cx: &mut Cx) {
        if let Some(ticket) = self.opening
            && let Some(result) = cx.finished(ticket)
        {
            self.opening = None;
            if let Ok(v) = result {
                open_chosen(cx, &v);
            }
        }
        self.start.poll(ui, cx);
    }
}

/// The `app.choose_file` params of "Open".
pub fn open_dialog() -> Value {
    json!({
        "mode": "open",
        "title": "Open image",
        "filters": [{
            "name": "Images",
            "patterns": ["*.png", "*.jpg", "*.jpeg", "*.webp", "*.anchan"],
        }],
    })
}

/// Opens the file an `app.choose_file` result names.
fn open_chosen(cx: &mut Cx, chosen: &Value) {
    if let Some(path) = chosen.get("path").and_then(Value::as_str) {
        let _ = cx.run("snap.open", json!({ "path": path }));
    }
}

/// Whether the session holds a Snap document.
fn has_document(cx: &Cx) -> bool {
    cx.session().snap().document().is_some()
}

impl Screen for SnapScreen {
    fn tool(&self) -> Tool {
        Tool::Snap
    }

    /// No tray: the inspector's colors dropdown offers the palettes.
    fn has_tray(&self) -> bool {
        false
    }

    fn context(&self) -> Context {
        Context::Snap
    }

    /// The file name, "Screenshot" for an unsaved capture, or "Snap" on the start screen.
    fn title(&self, cx: &mut Cx) -> String {
        if !has_document(cx) {
            return "Snap".into();
        }
        cx.session()
            .snap()
            .path()
            .and_then(|p| p.file_name())
            .map_or_else(|| "Screenshot".into(), |n| n.to_string_lossy().into_owned())
    }

    /// The image size, `1920 × 1080`.
    fn subtitle(&self, cx: &mut Cx) -> Option<String> {
        let state = cx.query("snap.inspect", json!({})).ok()?;
        let side = |k: &str| state.get(k).and_then(Value::as_u64);
        Some(format!("{} × {}", side("width")?, side("height")?))
    }

    fn header_start(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.editing = has_document(cx);
        self.poll(ui, cx);
        let t = cx.tokens;
        if self.editing && ui.add(Button::new(&t, "New capture")).clicked() {
            // Back to the start screen. Replacing the document is one undo step.
            let _ = cx.run("snap.new", json!({}));
        }
        if ui.add(Button::new(&t, "Open")).clicked() {
            self.open(cx);
        }
    }

    fn header_end(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.editing {
            export::header(ui, cx, &mut self.export);
        }
    }

    fn rail(&self, cx: &mut Cx) -> Vec<RailItem> {
        if !self.editing {
            return Vec::new();
        }
        let active = overlay::active_tool(cx);
        RAIL.iter()
            .map(|tool| RailItem {
                name: tool.name,
                icon: tool.icon,
                key: Some(tool.key),
                active: tool.id == active.as_str(),
                separator_before: tool.id == FIRST_UTILITY,
            })
            .collect()
    }

    /// The tools sit in two rows of six at the top of the inspector.
    fn tool_grid(&self) -> bool {
        true
    }

    fn rail_clicked(&mut self, index: usize, cx: &mut Cx) {
        if let Some(tool) = RAIL.get(index) {
            let _ = cx.run("snap.tool.set", json!({ "tool": tool.id }));
        }
    }

    fn stage(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.editing {
            // Input first, so this frame's render already shows its edits and the shape it
            // draws (a stage drawn before them would show each one a frame late).
            overlay::input(ui, cx, &mut self.view);
            stage::show(ui, cx, &mut self.view);
            overlay::show(ui, cx, &mut self.view);
            if self.view.canvas.take_released() && !cx.session().snap().selection().is_empty() {
                self.picked = true;
            }
        } else {
            start::show(ui, cx, &mut self.start);
        }
        stage::drop_files(ui, cx);
        close::show(ui, cx, &mut self.close);
    }

    /// Per `snap.close_behaviour`: closes, copies first, or asks "Keep this screenshot?".
    fn close_requested(&mut self, cx: &mut Cx) -> bool {
        close::request(cx, &mut self.close, &self.export)
    }

    fn take_close(&mut self) -> bool {
        close::take_done(&mut self.close)
    }

    fn tabs(&self) -> &'static [&'static str] {
        if self.editing { TABS } else { &[] }
    }

    /// Frame gives way to Style when a click on the stage selects something (see [`SnapScreen`]).
    fn take_tab(&mut self, current: usize) -> Option<usize> {
        (std::mem::take(&mut self.picked) && current == FRAME_TAB).then_some(STYLE_TAB)
    }

    fn inspector(&mut self, ui: &mut Ui, cx: &mut Cx, tab: usize) {
        if !self.editing {
            start::inspector(ui, cx);
            return;
        }
        match tab {
            FRAME_TAB => {
                looks::show(ui, cx);
                frame::show(ui, cx);
            }
            LAYERS_TAB => layers::show(ui, cx),
            _ => style::show(ui, cx),
        }
    }
}
