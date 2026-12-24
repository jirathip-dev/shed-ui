mod body;
mod input;
mod keys;

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClipboardEntry, ClipboardItem, Context, CursorStyle, EventEmitter, FocusHandle, Focusable,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, SharedString, Window,
    WrappedLine, div, point, px,
};

use crate::edit::Edit;

use body::{Body, index_at, spot};
pub use keys::Copy;
pub(crate) use keys::bind;
use keys::{Cut, NewLine, Paste};

/// What a [`Field`] tells its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldEvent {
    Changed,
    Submit,
    Escape,
    Move(bool),
    Focused,
    Files,
}

struct Laid {
    lines: Vec<WrappedLine>,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
}

/// A text field of one line or many.
#[expect(clippy::struct_excessive_bools, reason = "each flag is set on its own")]
pub struct Field {
    edit: Edit,
    placeholder: SharedString,
    focus: FocusHandle,
    many: bool,
    /// A list under the field takes the arrow keys and Tab.
    pub choosing: bool,
    /// The arrow keys go to the owner, which offers earlier texts.
    pub recalling: bool,
    /// The text is shown as stars and cannot be copied.
    pub secret: bool,
    /// Tab types spaces.
    pub indents: bool,
    /// Pasted text of this many bytes goes to the owner, as pasted files do.
    pub long: usize,
    max_height: Pixels,
    dragging: bool,
    laid: Option<Laid>,
    scroll: ScrollHandle,
    reveal: bool,
}

impl EventEmitter<FieldEvent> for Field {}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Field {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            edit: Edit::default(),
            placeholder: placeholder.into(),
            focus: cx.focus_handle().tab_stop(true),
            many: false,
            choosing: false,
            recalling: false,
            secret: false,
            indents: false,
            long: usize::MAX,
            max_height: px(200.),
            dragging: false,
            laid: None,
            scroll: ScrollHandle::new(),
            reveal: false,
        }
    }

    /// Let the text take several lines, scrolling past `max_height`.
    #[must_use]
    pub const fn many(mut self, max_height: Pixels) -> Self {
        (self.many, self.max_height) = (true, max_height);
        self
    }

    #[must_use]
    pub fn text(&self) -> &str {
        self.edit.text()
    }

    #[must_use]
    pub const fn cursor(&self) -> usize {
        self.edit.head()
    }

    pub fn set(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.edit.set(text);
        self.changed(cx);
    }

    /// Replace a stretch of the text, such as a word being completed.
    pub fn replace(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        self.edit.replace(Some(range), text);
        self.changed(cx);
    }

    pub fn set_placeholder(&mut self, text: impl Into<SharedString>) {
        self.placeholder = text.into();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.edit.select_all();
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.reveal = true;
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }

    fn go(&mut self, to: usize, select: bool, cx: &mut Context<Self>) {
        self.edit.go(to, select);
        self.reveal = true;
        cx.notify();
    }

    fn step(&mut self, to: usize, forward: bool, cx: &mut Context<Self>) {
        let held = self.edit.selection();
        let to = match (held.is_empty(), forward) {
            (true, _) => to,
            (false, true) => held.end,
            (false, false) => held.start,
        };
        self.go(to, false, cx);
    }

    fn spot(&self, index: usize) -> Option<Point<Pixels>> {
        let laid = self.laid.as_ref()?;
        spot(&laid.lines, index, laid.line_height)
    }

    fn vertical(&mut self, down: bool, select: bool, cx: &mut Context<Self>) {
        if (self.choosing || self.recalling) && !select {
            cx.emit(FieldEvent::Move(down));
            return;
        }
        let edge = if down { self.edit.text().len() } else { 0 };
        let to = self
            .spot(self.edit.head())
            .zip(self.laid.as_ref())
            .map_or(edge, |(at, laid)| {
                let y = at.y + laid.line_height * if down { 1.5 } else { -0.5 };
                if y < px(0.) || y > laid.bounds.size.height {
                    edge
                } else {
                    index_at(&laid.lines, point(at.x, y), laid.line_height)
                }
            });
        self.go(to, select, cx);
    }

    fn at_mouse(&self, position: Point<Pixels>) -> usize {
        self.laid.as_ref().map_or(0, |l| {
            let local = position - l.bounds.origin;
            index_at(&l.lines, point(local.x, local.y.max(px(0.))), l.line_height)
        })
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let at = self.at_mouse(event.position);
        match event.click_count {
            2 => self.edit.select_word(at),
            3.. => self.edit.select(&(self.edit.line_start(at)..self.edit.line_end(at))),
            _ => {
                self.edit.go(at, event.modifiers.shift);
                self.dragging = true;
            }
        }
        cx.emit(FieldEvent::Focused);
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.dragging {
            self.go(self.at_mouse(event.position), true, cx);
        }
    }

    const fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.dragging = false;
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        let owned = |e: &ClipboardEntry| match e {
            ClipboardEntry::String(s) => s.text().len() >= self.long,
            _ => true,
        };
        if item.entries().iter().any(owned) {
            cx.emit(FieldEvent::Files);
        } else {
            self.paste_text(cx);
        }
    }

    fn paste_text(&mut self, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        let text = item.entries().iter().find_map(|e| match e {
            ClipboardEntry::String(s) => Some(s.text().clone()),
            _ => None,
        });
        if let Some(text) = text {
            let text = text.replace("\r\n", "\n");
            let text = if self.many { text } else { text.replace('\n', " ") };
            self.edit.replace(None, &text);
            self.changed(cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.secret {
            return;
        }
        if self.edit.selected().is_empty() {
            cx.propagate();
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(self.edit.selected().to_owned()));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.secret {
            return;
        }
        self.copy(&Copy, window, cx);
        if !self.edit.selected().is_empty() {
            self.edit.replace(None, "");
            self.changed(cx);
        }
    }

    fn new_line(&mut self, _: &NewLine, _: &mut Window, cx: &mut Context<Self>) {
        if self.many {
            self.edit.replace(None, "\n");
            self.changed(cx);
        } else {
            cx.emit(FieldEvent::Move(false));
        }
    }

    fn delete(&mut self, to: usize, cx: &mut Context<Self>) {
        self.edit.delete_to(to);
        self.changed(cx);
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .key_context("Field")
            .track_focus(&self.focus)
            .w_full()
            .cursor(CursorStyle::IBeam);
        let root = Self::changes(Self::moves(root, cx), cx)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move));
        let body = Body(cx.entity());
        let inner = div().id("text").w_full().track_scroll(&self.scroll);
        if self.many {
            root.child(inner.max_h(self.max_height).overflow_y_scroll().child(body))
        } else {
            root.child(inner.overflow_hidden().child(body))
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    #[gpui::test]
    fn long_pasted_text_goes_to_the_owner_unless_asked_for_as_text(cx: &mut TestAppContext) {
        let (field, cx) = cx.add_window_view(|_, cx| {
            crate::init(cx);
            let mut field = Field::new("", cx).many(px(200.));
            field.long = 5;
            field
        });
        let files = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = files.clone();
        let _held = cx.update(|_, cx| {
            cx.subscribe(&field, move |_, event, _| {
                count.set(count.get() + u32::from(*event == FieldEvent::Files));
            })
        });
        cx.update(|window, cx| window.focus(&field.focus_handle(cx), cx));
        let mut paste = |text: &str, keys: &str| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
            cx.simulate_keystrokes(keys);
            (field.read_with(cx, |f, _| f.text().to_owned()), files.get())
        };
        assert_eq!(paste("four", "cmd-v"), ("four".to_owned(), 0));
        assert_eq!(paste("-five", "cmd-v"), ("four".to_owned(), 1));
        assert_eq!(paste("-five", "cmd-shift-v"), ("four-five".to_owned(), 1));
    }
}
