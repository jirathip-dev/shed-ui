mod body;
mod dress;
mod hold;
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
use dress::Hidden;
use dress::outside;
pub use dress::{Change, Chip, Ink, Manner, Press, Touch};
pub use hold::Hold;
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
    Take,
}

struct Laid {
    lines: Vec<WrappedLine>,
    hidden: Hidden,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
}

impl Laid {
    fn index_at(&self, position: Point<Pixels>) -> usize {
        self.hidden.source(index_at(&self.lines, position, self.line_height))
    }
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
    /// While it is empty, Tab and the right arrow take what the owner offers.
    pub offering: bool,
    /// The text is shown as stars and cannot be copied.
    pub secret: bool,
    /// Tab types spaces.
    pub indents: bool,
    pub hold: Hold,
    /// Pasted text of this many bytes goes to the owner, as pasted files do.
    pub long: usize,
    manner: Option<Manner>,
    touches: Vec<Touch>,
    /// Finds what is shown as a small box with a name.
    pub finds: Option<fn(&str) -> Vec<Chip>>,
    chips: Vec<Chip>,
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
            offering: false,
            secret: false,
            indents: false,
            hold: Hold::Free,
            long: usize::MAX,
            manner: None,
            touches: Vec::new(),
            finds: None,
            chips: Vec::new(),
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

    /// Style the text and its keys by `manner`, or as plain text.
    pub fn wear(&mut self, manner: Option<Manner>, cx: &mut Context<Self>) {
        self.manner = manner;
        self.dress();
        cx.notify();
    }

    fn dress(&mut self) {
        let dress = |m: Manner| (m.dress)(self.edit.text());
        self.touches = self.manner.map_or_default(dress);
        self.chips = self.finds.map_or_default(|find| find(self.edit.text()));
    }

    fn press(&mut self, press: Press, cx: &mut Context<Self>) -> bool {
        let Some(manner) = self.manner else { return false };
        let Some(change) = (manner.press)(self.edit.text(), &self.edit.selection(), press) else {
            return false;
        };
        self.edit.replace(Some(change.range), &change.text);
        self.edit.select(&change.select);
        self.changed(cx);
        true
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.dress();
        self.widen();
        self.reveal = true;
        cx.emit(FieldEvent::Changed);
        cx.notify();
    }

    fn widen(&mut self) {
        let held = self.edit.selection();
        let whole = outside(&self.chips, held.start, held.is_empty())..outside(&self.chips, held.end, true);
        if whole != held {
            self.edit.select(&whole);
        }
    }

    fn select(&mut self, range: &Range<usize>) {
        self.edit.select(range);
        self.widen();
    }

    fn go(&mut self, to: usize, select: bool, cx: &mut Context<Self>) {
        let forward = to > self.edit.head();
        self.edit.go(outside(&self.chips, to, forward), select);
        self.reveal = true;
        cx.notify();
    }

    fn takes(&self) -> bool {
        self.offering && self.edit.text().is_empty()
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
        spot(&laid.lines, laid.hidden.shown(index), laid.line_height)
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
                    laid.index_at(point(at.x, y))
                }
            });
        self.go(to, select, cx);
    }

    fn at_mouse(&self, position: Point<Pixels>) -> usize {
        self.laid.as_ref().map_or(0, |l| {
            let local = position - l.bounds.origin;
            l.index_at(point(local.x, local.y.max(px(0.))))
        })
    }

    fn crossed(&self, position: Point<Pixels>) -> Option<Range<usize>> {
        let laid = self.laid.as_ref()?;
        let local = position - laid.bounds.origin;
        let shown = index_at(&laid.lines, local, laid.line_height);
        laid.hidden.crossed(shown)
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if let Some(chip) = self.crossed(event.position) {
            self.replace(chip, "", cx);
            return;
        }
        let at = self.at_mouse(event.position);
        match event.click_count {
            2 => {
                self.edit.select_word(at);
                self.widen();
            }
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
            self.break_line(cx);
        } else {
            cx.emit(FieldEvent::Move(false));
        }
    }

    /// Start a new line at the cursor.
    pub fn break_line(&mut self, cx: &mut Context<Self>) {
        if !self.press(Press::Line, cx) {
            self.edit.replace(None, "\n");
            self.changed(cx);
        }
    }

    fn enter(&mut self, cx: &mut Context<Self>) {
        if self.waits(Hold::Sent, cx) {
            return;
        }
        if self.choosing || !self.press(Press::Enter, cx) {
            cx.emit(FieldEvent::Submit);
        }
    }

    fn tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            cx.emit(FieldEvent::Submit);
        } else if self.takes() {
            cx.emit(FieldEvent::Take);
        } else if self.press(Press::In, cx) {
        } else if self.indents {
            self.edit.replace(None, "    ");
            self.changed(cx);
        } else {
            window.focus_next(cx);
        }
    }

    fn tab_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.press(Press::Out, cx) {
            window.focus_prev(cx);
        }
    }

    fn delete(&mut self, to: usize, cx: &mut Context<Self>) {
        let forward = to > self.edit.head();
        self.edit.delete_to(outside(&self.chips, to, forward));
        self.changed(cx);
    }
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.is_last(window, cx);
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

    fn stars(text: &str) -> Vec<Chip> {
        let marks: Vec<usize> = text.match_indices('*').map(|(i, _)| i).collect();
        let pairs = marks.as_chunks::<2>().0.iter();
        let chips = pairs.map(|[from, to]| Chip {
            range: *from..to + 1,
            name: "Fix it".into(),
        });
        chips.collect()
    }

    #[gpui::test]
    fn a_chip_is_crossed_removed_and_copied_as_one(cx: &mut TestAppContext) {
        let (field, cx) = cx.add_window_view(|_, cx| {
            crate::init(cx);
            let mut field = Field::new("", cx).many(px(200.));
            field.finds = Some(stars);
            field.set("a *one two* b", cx);
            field
        });
        cx.update(|window, cx| window.focus(&field.focus_handle(cx), cx));
        let mut press = |keys: &str| {
            cx.simulate_keystrokes(keys);
            field.read_with(cx, |f, _| (f.text().to_owned(), f.edit.selection()))
        };
        let whole = "a *one two* b".to_owned();
        assert_eq!(press("left left"), (whole.clone(), 11..11));
        assert_eq!(press("left"), (whole.clone(), 2..2));
        assert_eq!(press("right"), (whole.clone(), 11..11));
        assert_eq!(press("alt-left"), (whole.clone(), 2..2));
        assert_eq!(press("shift-right cmd-c"), (whole.clone(), 2..11));
        assert_eq!(press("right backspace"), ("a  b".to_owned(), 2..2));
        assert_eq!(press("cmd-v"), (whole, 11..11));
        assert_eq!(press("left delete"), ("a  b".to_owned(), 2..2));
    }

    #[gpui::test]
    fn the_cross_of_a_chip_takes_it_out(cx: &mut TestAppContext) {
        let (field, cx) = cx.add_window_view(|_, cx| {
            crate::init(cx);
            let mut field = Field::new("", cx).many(px(200.));
            field.finds = Some(stars);
            field.set("a *one two* b", cx);
            field
        });
        let at = |cx: &mut gpui::VisualTestContext, shown: usize| {
            field.read_with(cx, |f, _| {
                let laid = f.laid.as_ref().unwrap();
                laid.bounds.origin + spot(&laid.lines, shown, laid.line_height).unwrap() + point(px(1.), px(4.))
            })
        };
        let end = field.read_with(cx, |f, _| f.laid.as_ref().unwrap().hidden.shown(11));
        let name = at(cx, 6);
        cx.simulate_click(name, gpui::Modifiers::default());
        assert_eq!(field.read_with(cx, |f, _| f.text().len()), 13);
        let cross = at(cx, end - "×\u{a0}".len());
        cx.simulate_click(cross, gpui::Modifiers::default());
        assert_eq!(field.read_with(cx, |f, _| f.text().to_owned()), "a  b");
    }
}
