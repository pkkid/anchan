//! The text tool, driven by synthetic events: placing, typing, caret moves, the selection,
//! coalesced updates, Esc and undo under the editor.
#![cfg(test)]

use anchan_canvas::display::{DisplayItem, TextEdit};
use anchan_canvas::tools::text::line_move;
use anchan_canvas::{Key, ToolId};
use anchan_core::AnnotationId;
use anchan_doc::style::TextStyle;
use anchan_doc::{Op, Shape, Text};
use serde_json::{Value, json};

use crate::support::{CTRL, NONE, Rig, SHIFT, cmd, p, pt};

fn edit(rig: &Rig) -> Option<TextEdit> {
    let list = rig.display();
    let mut it = list.items.iter().filter_map(|i| match i {
        DisplayItem::TextEdit(e) => Some((**e).clone()),
        _ => None,
    });
    let first = it.next();
    assert!(it.next().is_none());
    first
}

fn text_of(rig: &Rig, id: AnnotationId) -> String {
    match &rig.doc.annotation(id).unwrap().shape {
        Shape::Text { text, .. } => text.as_str().to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

fn key_of(v: &Value) -> Value {
    v["params"]["coalesce"].clone()
}

#[test]
fn a_click_places_a_caret_and_the_first_character_adds_the_text() {
    let mut rig = Rig::new(ToolId::Text);
    assert!(
        rig.click(40.0, 50.0).is_empty(),
        "a click alone adds nothing"
    );
    let e = edit(&rig).unwrap();
    assert_eq!(e.id, None);
    assert_eq!(e.origin, pt(40.0, 50.0));
    assert_eq!((e.text.as_str(), e.caret, e.anchor), ("", 0, 0));
    assert_eq!(e.style, TextStyle::default());

    let out = rig.typed("H");
    assert_eq!(
        out,
        [cmd(
            "snap.annot.add",
            json!({ "kind": "text", "geometry": { "origin": p(40.0, 50.0) }, "text": "H" })
        )]
    );
    let id = rig.doc.annotations()[0].id;
    let out = rig.typed("i\nyo");
    assert_eq!(out.len(), 4);
    let key = key_of(&out[0]);
    assert!(key.as_str().unwrap().starts_with("canvas-text-"));
    for (c, text) in out.iter().zip(["Hi", "Hi\n", "Hi\ny", "Hi\nyo"]) {
        assert_eq!(
            *c,
            cmd(
                "snap.annot.update",
                json!({ "ids": [id], "text": text, "coalesce": key })
            )
        );
    }
    assert_eq!(text_of(&rig, id), "Hi\nyo");
    let e = edit(&rig).unwrap();
    assert_eq!((e.id, e.caret), (Some(id), 5));
}

#[test]
fn typing_takes_letters_that_are_tool_shortcuts() {
    let mut rig = Rig::new(ToolId::Text);
    rig.click(10.0, 10.0);
    rig.typed("vpc");
    assert_eq!(rig.tool, ToolId::Text);
    assert_eq!(edit(&rig).unwrap().text, "vpc");
    // Not editing: the shortcut switches tools.
    rig.key(Key::Escape, NONE);
    let (out, _) = rig.key(Key::Char('v'), NONE);
    assert_eq!(out, [cmd("snap.tool.set", json!({ "tool": "select" }))]);
}

#[test]
fn caret_moves_selection_and_deletes() {
    let mut rig = Rig::new(ToolId::Text);
    rig.click(10.0, 10.0);
    rig.typed("ab\ncdé");
    let id = rig.doc.annotations()[0].id;
    // Left twice: before "d".
    rig.key(Key::Left, NONE);
    rig.key(Key::Left, NONE);
    assert_eq!(edit(&rig).unwrap().caret, 4);
    // Up keeps the column.
    rig.key(Key::Up, NONE);
    assert_eq!(edit(&rig).unwrap().caret, 1);
    // Shift+Right selects "b"; typing replaces it.
    rig.key(Key::Right, SHIFT);
    let e = edit(&rig).unwrap();
    assert_eq!((e.anchor, e.caret), (1, 2));
    rig.typed("X");
    assert_eq!(text_of(&rig, id), "aX\ncdé");
    // Down to the end of the shorter line; Backspace removes the multi-byte é.
    rig.key(Key::Down, NONE);
    rig.key(Key::Right, NONE);
    rig.key(Key::Right, NONE);
    assert_eq!(edit(&rig).unwrap().caret, "aX\ncdé".len());
    rig.key(Key::Backspace, NONE);
    assert_eq!(text_of(&rig, id), "aX\ncd");
    // Delete at the end does nothing and sends nothing.
    let (out, handled) = rig.key(Key::Delete, NONE);
    assert!(out.is_empty() && handled);
    // Ctrl+A then Delete clears it.
    rig.key(Key::Char('a'), CTRL);
    let e = edit(&rig).unwrap();
    assert_eq!((e.anchor, e.caret), (0, 5));
    rig.key(Key::Delete, NONE);
    assert_eq!(text_of(&rig, id), "");
    // Ending with no text deletes the annotation.
    let (out, handled) = rig.key(Key::Escape, NONE);
    assert!(handled);
    assert_eq!(out, [cmd("snap.annot.delete", json!({ "ids": [id] }))]);
    assert!(rig.doc.annotations().is_empty());
    assert_eq!(edit(&rig), None);
}

#[test]
fn esc_ends_editing_then_clears_the_selection() {
    let mut rig = Rig::new(ToolId::Text);
    rig.click(10.0, 10.0);
    rig.typed("hi");
    let (out, handled) = rig.key(Key::Escape, NONE);
    assert!(out.is_empty() && handled);
    assert_eq!(edit(&rig), None);
    assert_eq!(rig.doc.annotations().len(), 1);
    // An empty, never added text just goes away.
    rig.click(200.0, 200.0);
    let (out, handled) = rig.key(Key::Escape, NONE);
    assert!(out.is_empty() && handled);
    assert_eq!(rig.doc.annotations().len(), 1);
}

#[test]
fn clicking_an_existing_text_selects_and_edits_it_in_a_new_step() {
    let mut rig = Rig::new(ToolId::Text);
    let id = rig.add_shape(Shape::Text {
        origin: pt(100.0, 100.0),
        text: Text::new("old").unwrap(),
        style: TextStyle::default(),
    });
    let out = rig.click(105.0, 105.0);
    assert_eq!(out, [cmd("snap.annot.select", json!({ "ids": [id] }))]);
    let e = edit(&rig).unwrap();
    assert_eq!((e.id, e.text.as_str(), e.caret), (Some(id), "old", 3));
    let first = rig.typed("!");
    assert_eq!(text_of(&rig, id), "old!");
    // A click elsewhere ends it and starts a new text; editing it again is a new session.
    rig.click(10.0, 250.0);
    assert_eq!(edit(&rig).unwrap().id, None);
    rig.click(105.0, 105.0);
    let second = rig.typed("?");
    assert_ne!(key_of(&first[0]), key_of(&second[0]));
    assert_eq!(text_of(&rig, id), "old!?");
    // Ctrl+Enter ends editing too.
    let (_, handled) = rig.key(Key::Enter, CTRL);
    assert!(handled);
    assert_eq!(edit(&rig), None);
}

#[test]
fn an_undo_under_the_editor_is_adopted() {
    let mut rig = Rig::new(ToolId::Text);
    let id = rig.add_shape(Shape::Text {
        origin: pt(100.0, 100.0),
        text: Text::new("hello").unwrap(),
        style: TextStyle::default(),
    });
    rig.click(105.0, 105.0);
    // The session (an undo) puts back a shorter text.
    let mut a = rig.doc.annotation(id).unwrap().clone();
    if let Shape::Text { text, .. } = &mut a.shape {
        *text = Text::new("he").unwrap();
    }
    rig.doc.apply(Op::Update { annotation: a }).unwrap();
    rig.typed("y");
    assert_eq!(text_of(&rig, id), "hey");
}

#[test]
fn a_refused_add_ends_editing() {
    let mut rig = Rig::new(ToolId::Text);
    rig.apply = false;
    rig.click(10.0, 10.0);
    rig.typed("a");
    // 'x' is no tool's shortcut, so with editing over it does nothing.
    let (out, handled) = rig.key(Key::Char('x'), NONE);
    assert!(out.is_empty() && !handled);
    assert_eq!(edit(&rig), None);
}

#[test]
fn control_characters_are_dropped_and_the_wheel_sizes_the_font() {
    let mut rig = Rig::new(ToolId::Text);
    rig.click(10.0, 10.0);
    let (out, handled) = rig.key(Key::Char('\u{7}'), NONE);
    assert!(out.is_empty() && handled);
    let (out, handled) = rig.key(Key::Tab, NONE);
    assert!(out.is_empty() && !handled);
    let (out, handled) = rig.wheel(-1.0, NONE);
    assert!(handled);
    assert_eq!(
        out,
        [cmd(
            "snap.tool.style.set",
            json!({ "tool": "text", "style": { "size": 21.0 } })
        )]
    );
}

#[test]
fn line_moves_keep_the_column() {
    let s = "abcd\nx\nwxyz";
    assert_eq!(line_move(s, 3, false), 6, "to the end of a short line");
    assert_eq!(line_move(s, 6, false), 8);
    assert_eq!(line_move(s, 8, false), s.len());
    assert_eq!(line_move(s, 10, true), 6);
    assert_eq!(line_move(s, 2, true), 0);
}

#[test]
fn undoing_the_add_ends_editing_instead_of_adding_it_back() {
    let mut rig = Rig::new(ToolId::Text);
    rig.click(10.0, 10.0);
    rig.typed("a");
    let id = rig.doc.annotations()[0].id;
    // The session undoes the add right after the first character.
    rig.doc.apply(Op::Delete { ids: vec![id] }).unwrap();
    let (out, handled) = rig.key(Key::Char('c'), NONE);
    assert!(rig.doc.annotations().is_empty());
    assert_eq!(edit(&rig), None);
    // With editing over, the letter is the crop shortcut.
    assert!(handled);
    assert_eq!(out, [cmd("snap.tool.set", json!({ "tool": "crop" }))]);
}
