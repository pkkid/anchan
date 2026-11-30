//! The text tool: place text and edit it in place.
//!
//! - **Place.** A click on empty canvas starts a new text there, with the caret at its
//!   origin. Nothing is added until the first character, which sends `snap.annot.add { kind:
//!   text, geometry: { origin }, text }`, so an abandoned click leaves nothing behind and the
//!   text is in the document from its first character on (a tool switch never loses it).
//! - **Edit.** A click on an existing text selects it (`snap.annot.select`) and edits it with
//!   the caret at its end. Every change sends `snap.annot.update { ids, text, coalesce }`
//!   with one key per editing session, so a run of typing is one undo step.
//! - **Keys** while editing: characters insert (replacing the selection), Enter starts a new
//!   line, Backspace and Delete remove a character or the selection, Left and Right move by
//!   character and Up and Down by line (Shift extends the selection), Ctrl+A selects all.
//!   Esc or Ctrl+Enter ends editing, and so does a click elsewhere. Ending with no text left
//!   deletes the annotation.
//! - **Undo while editing.** When the document's text changes under the editor (an undo), the
//!   editor takes the document's text and keeps the caret where it can. When the text is not
//!   in the document (its add undone or refused, or it was deleted), editing ends.
//!
//! The canvas cannot measure glyphs, so the caret and selection go out as byte offsets in a
//! [`DisplayItem::TextEdit`] and the UI draws them with its fonts. The wheel changes the tool's
//! font size through `snap.tool.style.set`.

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::json;
use shade_core::{AnnotationId, Point};
use shade_doc::Shape;
use shade_doc::annotation::MAX_TEXT_LEN;
use shade_doc::style::{FontSize, TextStyle};

use crate::display::{DisplayItem, DisplayList, TextEdit};
use crate::input::{Key, Modifiers};
use crate::tool::{Command, Context, Tool, ToolCx, ToolId};
use crate::tools::{parse_style, wheel_change};

/// Counts editing sessions for their coalesce keys, across tool instances.
static SESSIONS: AtomicU64 = AtomicU64::new(0);

/// One editing session.
#[derive(Debug, Clone)]
struct Edit {
    /// The annotation, once it is in the document.
    id: Option<AnnotationId>,
    origin: Point,
    text: String,
    caret: usize,
    anchor: usize,
    style: TextStyle,
    /// The text the document holds, as last sent or seen.
    sent: String,
    key: String,
}

impl Edit {
    fn new(id: Option<AnnotationId>, origin: Point, text: String, style: TextStyle) -> Edit {
        let n = SESSIONS.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        let end = text.len();
        Edit {
            id,
            origin,
            sent: text.clone(),
            text,
            caret: end,
            anchor: end,
            style,
            key: format!("canvas-text-{n}"),
        }
    }

    fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    /// Replaces the selection with `s`; false when the text would grow past its limit.
    fn insert(&mut self, s: &str) -> bool {
        let (a, b) = self.selection();
        if self.text.len() - (b - a) + s.len() > MAX_TEXT_LEN {
            return false;
        }
        self.text.replace_range(a..b, s);
        self.caret = a + s.len();
        self.anchor = self.caret;
        true
    }

    /// Removes the selection, or the character before (`back`) or after the caret.
    fn remove(&mut self, back: bool) -> bool {
        let (mut a, mut b) = self.selection();
        if a == b {
            if back {
                a = prev_boundary(&self.text, a);
            } else {
                b = next_boundary(&self.text, b);
            }
        }
        if a == b {
            return false;
        }
        self.text.replace_range(a..b, "");
        self.caret = a;
        self.anchor = a;
        true
    }

    /// Moves the caret to `to`; Shift keeps the anchor so the selection grows.
    fn go(&mut self, to: usize, extend: bool) {
        self.caret = to;
        if !extend {
            self.anchor = to;
        }
    }

    fn horizontal(&mut self, left: bool, extend: bool) {
        let (a, b) = self.selection();
        let to = match (a != b && !extend, left) {
            (true, true) => a,
            (true, false) => b,
            (false, true) => prev_boundary(&self.text, self.caret),
            (false, false) => next_boundary(&self.text, self.caret),
        };
        self.go(to, extend);
    }

    fn vertical(&mut self, up: bool, extend: bool) {
        let to = line_move(&self.text, self.caret, up);
        self.go(to, extend);
    }

    /// Takes the document's text when it changed under the editor (an undo).
    fn adopt(&mut self, text: &str, origin: Point, style: &TextStyle) {
        self.origin = origin;
        if self.style != *style {
            self.style = style.clone();
        }
        if text == self.sent {
            return;
        }
        self.text = text.to_owned();
        self.sent = self.text.clone();
        self.caret = floor_boundary(&self.text, self.caret);
        self.anchor = floor_boundary(&self.text, self.anchor);
    }
}

/// The byte offset of the character boundary before `i`.
fn prev_boundary(s: &str, i: usize) -> usize {
    s[..i].char_indices().next_back().map_or(0, |(j, _)| j)
}

/// The byte offset of the character boundary after `i`.
fn next_boundary(s: &str, i: usize) -> usize {
    s[i..].chars().next().map_or(i, |c| i + c.len_utf8())
}

/// `i` clamped into `s` and moved back to a character boundary.
fn floor_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The caret one line up or down from `i`, at the same column (in characters) where the line
/// is long enough, else at its end. From the first line up goes to the start, from the last
/// line down to the end.
pub fn line_move(s: &str, i: usize, up: bool) -> usize {
    let start = s[..i].rfind('\n').map_or(0, |j| j + 1);
    let col = s[start..i].chars().count();
    let (from, to) = if up {
        if start == 0 {
            return 0;
        }
        let end = start - 1;
        (s[..end].rfind('\n').map_or(0, |j| j + 1), end)
    } else {
        let Some(nl) = s[i..].find('\n') else {
            return s.len();
        };
        let from = i + nl + 1;
        (from, s[from..].find('\n').map_or(s.len(), |j| from + j))
    };
    s[from..to]
        .char_indices()
        .nth(col)
        .map_or(to, |(j, _)| from + j)
}

/// True for a character a text annotation may hold.
fn allowed(c: char) -> bool {
    !c.is_control() || c == '\n' || c == '\t'
}

/// The text tool.
#[derive(Debug, Clone, Default)]
pub struct TextTool {
    edit: Option<Edit>,
}

impl TextTool {
    /// True while a text is being edited.
    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }

    /// Brings the editor in step with the document.
    fn sync(&mut self, ctx: &Context<'_>) {
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        let Some(id) = edit.id else {
            return;
        };
        match ctx.doc.annotation(id).map(|a| &a.shape) {
            Some(Shape::Text {
                origin,
                text,
                style,
            }) => edit.adopt(text.as_str(), *origin, style),
            // Undone, deleted or refused: that stands, so editing ends.
            _ => self.edit = None,
        }
    }

    /// Sends the edited text: an add for the first character, then coalesced updates.
    fn send(&mut self, cx: &mut ToolCx<'_, '_>) {
        let Some(edit) = self.edit.as_mut() else {
            return;
        };
        if edit.text == edit.sent && edit.id.is_some() {
            return;
        }
        match edit.id {
            Some(id) => cx.emit(Command::new(
                "snap.annot.update",
                json!({ "ids": [id], "text": edit.text, "coalesce": edit.key }),
            )),
            None => {
                if edit.text.is_empty() {
                    return;
                }
                // The engine gives the next id to the next annotation added.
                edit.id = cx.ctx.doc.next_annotation_id();
                cx.emit(Command::new(
                    "snap.annot.add",
                    json!({
                        "kind": "text",
                        "geometry": { "origin": edit.origin },
                        "text": edit.text,
                    }),
                ));
            }
        }
        edit.sent = edit.text.clone();
    }

    /// Ends editing; a text left empty is deleted.
    fn finish(&mut self, cx: &mut ToolCx<'_, '_>) -> bool {
        let Some(edit) = self.edit.take() else {
            return false;
        };
        if let (Some(id), true) = (edit.id, edit.text.is_empty()) {
            cx.emit(Command::delete(&[id]));
        }
        true
    }
}

impl Tool for TextTool {
    fn id(&self) -> ToolId {
        ToolId::Text
    }

    fn pointer_down(&mut self, cx: &mut ToolCx<'_, '_>, p: Point, _: Modifiers) {
        self.sync(cx.ctx);
        let hit = cx
            .ctx
            .hit(p)
            .and_then(|h| match cx.ctx.doc.annotation(h.id).map(|a| &a.shape) {
                Some(Shape::Text {
                    origin,
                    text,
                    style,
                }) => Some((h.id, *origin, text.as_str().to_owned(), style.clone())),
                _ => None,
            });
        if let Some((id, ..)) = &hit
            && self.edit.as_ref().and_then(|e| e.id) == Some(*id)
        {
            return;
        }
        self.finish(cx);
        match hit {
            Some((id, origin, text, style)) => {
                if !cx.ctx.is_selected(id) || cx.ctx.selection.len() != 1 {
                    cx.emit(Command::select(&[id]));
                }
                self.edit = Some(Edit::new(Some(id), origin, text, style));
            }
            None => {
                let style = parse_style(cx.ctx).unwrap_or_default();
                self.edit = Some(Edit::new(None, p, String::new(), style));
            }
        }
    }

    fn key(&mut self, cx: &mut ToolCx<'_, '_>, key: Key, mods: Modifiers) -> bool {
        self.sync(cx.ctx);
        let Some(edit) = self.edit.as_mut() else {
            return false;
        };
        let changed = match key {
            Key::Char(c) if mods.ctrl && !mods.alt => {
                if c.eq_ignore_ascii_case(&'a') {
                    edit.anchor = 0;
                    edit.caret = edit.text.len();
                    return true;
                }
                return false;
            }
            Key::Char(c) => {
                if !allowed(c) {
                    return true;
                }
                let mut buf = [0u8; 4];
                edit.insert(c.encode_utf8(&mut buf))
            }
            Key::Enter if mods.ctrl => return self.finish(cx),
            Key::Enter => edit.insert("\n"),
            Key::Backspace => edit.remove(true),
            Key::Delete => edit.remove(false),
            Key::Left | Key::Right => {
                edit.horizontal(key == Key::Left, mods.shift);
                false
            }
            Key::Up | Key::Down => {
                edit.vertical(key == Key::Up, mods.shift);
                false
            }
            Key::Escape | Key::Tab => return false,
        };
        if changed {
            self.send(cx);
        }
        true
    }

    fn escape(&mut self, cx: &mut ToolCx<'_, '_>) -> bool {
        self.sync(cx.ctx);
        self.finish(cx)
    }

    fn wheel(&mut self, cx: &mut ToolCx<'_, '_>, _: Point, _: f64, dy: f64, _: Modifiers) -> bool {
        if dy == 0.0 {
            return false;
        }
        let style: TextStyle = parse_style(cx.ctx).unwrap_or_default();
        if let Some(size) = wheel_change(style.size.get(), dy, FontSize::MIN, FontSize::MAX) {
            cx.emit(Command::new(
                "snap.tool.style.set",
                json!({ "tool": "text", "style": { "size": size } }),
            ));
        }
        true
    }

    fn display(&self, _: &Context<'_>, out: &mut DisplayList) {
        if let Some(e) = &self.edit {
            out.push(DisplayItem::TextEdit(Box::new(TextEdit {
                id: e.id,
                origin: e.origin,
                text: e.text.clone(),
                caret: e.caret,
                anchor: e.anchor,
                style: e.style.clone(),
            })));
        }
    }
}
