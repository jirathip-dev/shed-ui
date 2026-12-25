use gpui::prelude::*;
use gpui::{App, Context, Div, KeyBinding, actions};

use super::{Field, FieldEvent, Hold};

actions!(
    field,
    [
        Backspace,
        Delete,
        DeleteWord,
        DeleteLine,
        Left,
        Right,
        Up,
        Down,
        WordLeft,
        WordRight,
        LineStart,
        LineEnd,
        TextStart,
        TextEnd,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectLineStart,
        SelectLineEnd,
        SelectTextStart,
        SelectTextEnd,
        SelectAll,
        Paste,
        PasteText,
        Cut,
        Copy,
        Undo,
        Redo,
        Enter,
        NewLine,
        Tab,
        TabBack,
        Escape,
    ]
);

const CONTEXT: Option<&str> = Some("Field");

pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, CONTEXT),
        KeyBinding::new("shift-backspace", Backspace, CONTEXT),
        KeyBinding::new("delete", Delete, CONTEXT),
        KeyBinding::new("alt-backspace", DeleteWord, CONTEXT),
        KeyBinding::new("cmd-backspace", DeleteLine, CONTEXT),
        KeyBinding::new("left", Left, CONTEXT),
        KeyBinding::new("right", Right, CONTEXT),
        KeyBinding::new("up", Up, CONTEXT),
        KeyBinding::new("down", Down, CONTEXT),
        KeyBinding::new("alt-left", WordLeft, CONTEXT),
        KeyBinding::new("alt-right", WordRight, CONTEXT),
        KeyBinding::new("cmd-left", LineStart, CONTEXT),
        KeyBinding::new("cmd-right", LineEnd, CONTEXT),
        KeyBinding::new("home", LineStart, CONTEXT),
        KeyBinding::new("end", LineEnd, CONTEXT),
        KeyBinding::new("ctrl-a", LineStart, CONTEXT),
        KeyBinding::new("ctrl-e", LineEnd, CONTEXT),
        KeyBinding::new("cmd-up", TextStart, CONTEXT),
        KeyBinding::new("cmd-down", TextEnd, CONTEXT),
        KeyBinding::new("shift-left", SelectLeft, CONTEXT),
        KeyBinding::new("shift-right", SelectRight, CONTEXT),
        KeyBinding::new("shift-up", SelectUp, CONTEXT),
        KeyBinding::new("shift-down", SelectDown, CONTEXT),
        KeyBinding::new("alt-shift-left", SelectWordLeft, CONTEXT),
        KeyBinding::new("alt-shift-right", SelectWordRight, CONTEXT),
        KeyBinding::new("cmd-shift-left", SelectLineStart, CONTEXT),
        KeyBinding::new("cmd-shift-right", SelectLineEnd, CONTEXT),
        KeyBinding::new("cmd-shift-up", SelectTextStart, CONTEXT),
        KeyBinding::new("cmd-shift-down", SelectTextEnd, CONTEXT),
        KeyBinding::new("cmd-a", SelectAll, CONTEXT),
        KeyBinding::new("cmd-v", Paste, CONTEXT),
        KeyBinding::new("cmd-shift-v", PasteText, CONTEXT),
        KeyBinding::new("cmd-x", Cut, CONTEXT),
        KeyBinding::new("cmd-c", Copy, CONTEXT),
        KeyBinding::new("cmd-z", Undo, CONTEXT),
        KeyBinding::new("cmd-shift-z", Redo, CONTEXT),
        KeyBinding::new("enter", Enter, CONTEXT),
        KeyBinding::new("shift-enter", NewLine, CONTEXT),
        KeyBinding::new("alt-enter", NewLine, CONTEXT),
        KeyBinding::new("tab", Tab, CONTEXT),
        KeyBinding::new("shift-tab", TabBack, CONTEXT),
        KeyBinding::new("escape", Escape, CONTEXT),
    ]);
}

impl Field {
    pub(super) fn moves(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|f, _: &Left, _, cx| f.step(f.edit.before(f.edit.head()), false, cx)))
            .on_action(cx.listener(|f, _: &Right, _, cx| {
                if f.takes() {
                    cx.emit(FieldEvent::Take);
                } else {
                    f.step(f.edit.after(f.edit.head()), true, cx);
                }
            }))
            .on_action(cx.listener(|f, _: &Up, _, cx| f.vertical(false, false, cx)))
            .on_action(cx.listener(|f, _: &Down, _, cx| f.vertical(true, false, cx)))
            .on_action(cx.listener(|f, _: &WordLeft, _, cx| f.go(f.edit.word_before(f.edit.head()), false, cx)))
            .on_action(cx.listener(|f, _: &WordRight, _, cx| f.go(f.edit.word_after(f.edit.head()), false, cx)))
            .on_action(cx.listener(|f, _: &LineStart, _, cx| f.go(f.edit.line_start(f.edit.head()), false, cx)))
            .on_action(cx.listener(|f, _: &LineEnd, _, cx| f.go(f.edit.line_end(f.edit.head()), false, cx)))
            .on_action(cx.listener(|f, _: &TextStart, _, cx| f.go(0, false, cx)))
            .on_action(cx.listener(|f, _: &TextEnd, _, cx| f.go(usize::MAX, false, cx)))
            .on_action(cx.listener(|f, _: &SelectLeft, _, cx| f.go(f.edit.before(f.edit.head()), true, cx)))
            .on_action(cx.listener(|f, _: &SelectRight, _, cx| f.go(f.edit.after(f.edit.head()), true, cx)))
            .on_action(cx.listener(|f, _: &SelectUp, _, cx| f.vertical(false, true, cx)))
            .on_action(cx.listener(|f, _: &SelectDown, _, cx| f.vertical(true, true, cx)))
            .on_action(cx.listener(|f, _: &SelectWordLeft, _, cx| f.go(f.edit.word_before(f.edit.head()), true, cx)))
            .on_action(cx.listener(|f, _: &SelectWordRight, _, cx| f.go(f.edit.word_after(f.edit.head()), true, cx)))
            .on_action(cx.listener(|f, _: &SelectLineStart, _, cx| f.go(f.edit.line_start(f.edit.head()), true, cx)))
            .on_action(cx.listener(|f, _: &SelectLineEnd, _, cx| f.go(f.edit.line_end(f.edit.head()), true, cx)))
            .on_action(cx.listener(|f, _: &SelectTextStart, _, cx| f.go(0, true, cx)))
            .on_action(cx.listener(|f, _: &SelectTextEnd, _, cx| f.go(usize::MAX, true, cx)))
            .on_action(cx.listener(|f, _: &SelectAll, _, cx| f.select_all(cx)))
    }

    pub(super) fn changes(root: Div, cx: &Context<Self>) -> Div {
        root.on_action(cx.listener(|f, _: &Backspace, _, cx| f.delete(f.edit.before(f.edit.head()), cx)))
            .on_action(cx.listener(|f, _: &Delete, _, cx| f.delete(f.edit.after(f.edit.head()), cx)))
            .on_action(cx.listener(|f, _: &DeleteWord, _, cx| f.delete(f.edit.word_before(f.edit.head()), cx)))
            .on_action(cx.listener(|f, _: &DeleteLine, _, cx| f.delete(f.edit.line_start(f.edit.head()), cx)))
            .on_action(cx.listener(|f, _: &Undo, _, cx| {
                if !f.edit.undo() {
                    cx.propagate();
                }
                f.changed(cx);
            }))
            .on_action(cx.listener(|f, _: &Redo, _, cx| {
                f.edit.redo();
                f.changed(cx);
            }))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(|f, _: &PasteText, _, cx| f.paste_text(cx)))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::new_line))
            .on_action(cx.listener(|f, _: &Enter, _, cx| f.enter(cx)))
            .on_action(cx.listener(|this, _: &Escape, _, cx| {
                if !this.waits(Hold::Dropped, cx) {
                    cx.emit(FieldEvent::Escape);
                }
            }))
            .on_action(cx.listener(|f, _: &Tab, window, cx| f.tab(window, cx)))
            .on_action(cx.listener(|f, _: &TabBack, window, cx| f.tab_back(window, cx)))
    }
}
