use gpui::{App, Context, Entity, Focusable as _, Global, WeakEntity, Window};

use super::{Field, FieldEvent};

/// Words that are on their way into a field, such as dictated ones.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Hold {
    #[default]
    Free,
    Held,
    Sent,
    Dropped,
}

#[derive(Default)]
struct Last(Option<WeakEntity<Field>>);

impl Global for Last {}

impl Field {
    /// The field that is written in now.
    pub fn focused(window: &Window, cx: &App) -> Option<Entity<Self>> {
        let last = cx.try_global::<Last>()?.0.as_ref()?.upgrade()?;
        last.focus_handle(cx).is_focused(window).then_some(last)
    }

    pub(super) fn is_last(&self, window: &Window, cx: &mut Context<Self>) {
        let own = cx.weak_entity();
        if self.focus.is_focused(window) && cx.try_global::<Last>().is_none_or(|l| l.0.as_ref() != Some(&own)) {
            cx.set_global(Last(Some(own)));
        }
    }

    /// Write words at the cursor, apart from the words around it.
    pub fn put(&mut self, words: &str, cx: &mut Context<Self>) {
        if words.is_empty() {
            return;
        }
        let blank = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let held = self.edit.selection();
        let front = self.text().get(..held.start).unwrap_or_default();
        let back = self.text().get(held.end..).unwrap_or_default();
        let before = if blank(front.chars().next_back()) { "" } else { " " };
        let after = if blank(back.chars().next()) { "" } else { " " };
        let words = if self.many {
            words.to_owned()
        } else {
            words.replace('\n', " ")
        };
        self.edit.replace(None, &format!("{before}{words}{after}"));
        self.changed(cx);
    }

    pub fn submit(&self, cx: &mut Context<Self>) {
        cx.emit(FieldEvent::Submit);
    }

    pub(super) fn waits(&mut self, then: Hold, cx: &mut Context<Self>) -> bool {
        let waits = self.hold != Hold::Free;
        if waits {
            self.hold = then;
            cx.notify();
        }
        waits
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, px};

    use super::*;

    #[gpui::test]
    fn a_field_waits_for_the_words_that_are_on_their_way(cx: &mut TestAppContext) {
        let (field, cx) = cx.add_window_view(|_, cx| {
            crate::init(cx);
            let mut field = Field::new("", cx).many(px(200.));
            field.set("Fix it", cx);
            field
        });
        let sent = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = sent.clone();
        let _held = cx.update(|_, cx| {
            cx.subscribe(&field, move |_, event, _| {
                count.set(count.get() + u32::from(*event == FieldEvent::Submit));
            })
        });
        assert!(cx.update(|window, cx| Field::focused(window, cx)).is_none());
        cx.update(|window, cx| window.focus(&field.focus_handle(cx), cx));
        cx.run_until_parked();
        let now = cx.update(|window, cx| Field::focused(window, cx));
        assert_eq!(now.map(|f| f.entity_id()), Some(field.entity_id()));
        field.update(cx, |f, _| f.hold = Hold::Held);
        cx.simulate_keystrokes("enter");
        assert_eq!((field.read_with(cx, |f, _| f.hold), sent.get()), (Hold::Sent, 0));
        cx.simulate_keystrokes("escape");
        assert_eq!(field.read_with(cx, |f, _| f.hold), Hold::Dropped);
        field.update(cx, |f, cx| {
            f.hold = Hold::Free;
            f.put("today", cx);
        });
        assert_eq!(field.read_with(cx, |f, _| f.text().to_owned()), "Fix it today");
        cx.simulate_keystrokes("enter");
        assert_eq!(sent.get(), 1);
    }
}
