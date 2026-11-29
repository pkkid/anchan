//! Window requests: what commands ask the UI to do with windows.
//!
//! The engine owns no windows. A command such as `app.open` pushes a [`WindowRequest`] onto the
//! session's outbox ([`Session::take_window_requests`](crate::Session::take_window_requests)),
//! and the UI drains it once per frame and acts on each request in order. A headless session is
//! never drained; the outbox keeps at most [`MAX_PENDING`] requests, dropping the oldest, so it
//! cannot grow without bound.

use std::collections::VecDeque;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The most requests the outbox holds before it drops the oldest.
pub const MAX_PENDING: usize = 256;

/// A Shade window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum Tool {
    /// The Snap editor.
    #[serde(rename = "snap")]
    Snap,
    /// The Pick window.
    #[serde(rename = "pick")]
    Pick,
    /// The mini picker.
    #[serde(rename = "pick-mini")]
    PickMini,
    /// The ruler.
    #[serde(rename = "ruler")]
    Ruler,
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
    /// Show a short message in the focused Shade window.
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
        if self.pending.len() >= MAX_PENDING {
            self.pending.pop_front();
        }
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
    fn an_undrained_outbox_keeps_only_the_newest() {
        let mut out = Outbox::default();
        for i in 0..MAX_PENDING + 3 {
            out.push(WindowRequest::Toast {
                message: i.to_string(),
            });
        }
        let all = out.take();
        assert_eq!(all.len(), MAX_PENDING);
        assert_eq!(
            all[0],
            WindowRequest::Toast {
                message: "3".into()
            }
        );
    }

    #[test]
    fn tools_and_requests_serialize_as_the_catalogue_names() {
        assert_eq!(json!(Tool::PickMini), json!("pick-mini"));
        assert_eq!(
            json!(WindowRequest::ShowWindowMenu { tool: Tool::Ruler }),
            json!({"kind": "show_window_menu", "tool": "ruler"})
        );
    }
}
