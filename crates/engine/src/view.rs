//! Window requests: what commands ask the UI to do with windows.
//!
//! The engine owns no windows. A command such as `app.open` pushes a [`WindowRequest`] onto the
//! session's outbox ([`Session::take_window_requests`](crate::Session::take_window_requests)),
//! and the UI drains it once per frame and acts on each request in order. A session without a
//! window has no one to act, so it ignores pushes and the outbox stays empty.

use std::collections::VecDeque;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// An Anchan window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum Tool {
    /// The Snap editor.
    #[serde(rename = "snap")]
    Snap,
    /// The Pick window.
    #[serde(rename = "pick")]
    Pick,
    /// The ruler.
    #[serde(rename = "ruler")]
    Ruler,
}

impl Tool {
    /// The setting that holds the size the main window shows this tool in (`snap.mode`,
    /// `pick.mode`), or `None` for the ruler, which has one size.
    pub const fn mode_key(self) -> Option<&'static str> {
        match self {
            Tool::Snap => Some("snap.mode"),
            Tool::Pick => Some("pick.mode"),
            Tool::Ruler => None,
        }
    }
}

/// The size the main window shows a tool in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// The whole editor: tool switcher, rail, stage and inspector.
    #[default]
    Full,
    /// A small fixed-size window with the tool's essentials.
    Mini,
}

impl Mode {
    /// The other size.
    pub const fn other(self) -> Mode {
        match self {
            Mode::Full => Mode::Mini,
            Mode::Mini => Mode::Full,
        }
    }

    /// The id stored in settings: `full` or `mini`.
    pub const fn id(self) -> &'static str {
        match self {
            Mode::Full => "full",
            Mode::Mini => "mini",
        }
    }
}

/// One thing the UI should do with its windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WindowRequest {
    /// Open the tool's window, or raise it when it is open.
    OpenTool {
        /// Which window.
        tool: Tool,
    },
    /// Close the tool's window. Closing a closed window does nothing.
    CloseTool {
        /// Which window.
        tool: Tool,
    },
    /// Show the compositor's window menu for the tool's window (GNOME: "Always on Top").
    ShowWindowMenu {
        /// Which window.
        tool: Tool,
    },
    /// Show a short message in the focused Anchan window.
    Toast {
        /// The text shown.
        message: String,
    },
}

/// The window requests waiting for the UI, oldest first.
#[derive(Debug, Default)]
pub(crate) struct Outbox {
    pending: VecDeque<WindowRequest>,
}

impl Outbox {
    pub(crate) fn push(&mut self, request: WindowRequest) {
        self.pending.push_back(request);
    }

    pub(crate) fn take(&mut self) -> Vec<WindowRequest> {
        self.pending.drain(..).collect()
    }

    pub(crate) fn len(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn requests_drain_in_order() {
        let mut out = Outbox::default();
        out.push(WindowRequest::OpenTool { tool: Tool::Pick });
        out.push(WindowRequest::Toast {
            message: "Copied".into(),
        });
        assert_eq!(out.len(), 2);
        assert_eq!(
            out.take(),
            [
                WindowRequest::OpenTool { tool: Tool::Pick },
                WindowRequest::Toast {
                    message: "Copied".into()
                }
            ]
        );
        assert!(out.take().is_empty());
    }

    #[test]
    fn tools_and_requests_serialize_as_the_catalogue_names() {
        assert_eq!(json!(Tool::Pick), json!("pick"));
        assert_eq!(json!(Mode::Mini), json!(Mode::Mini.id()));
        assert_eq!(Mode::Full.other(), Mode::Mini);
        assert_eq!(
            json!(WindowRequest::ShowWindowMenu { tool: Tool::Ruler }),
            json!({"kind": "show_window_menu", "tool": "ruler"})
        );
    }
}
