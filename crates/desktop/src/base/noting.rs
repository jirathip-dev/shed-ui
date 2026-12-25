use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Focusable as _, Subscription, Window, div, px};
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, Theme, button, icon_button};

use crate::base::here::{Here, News, Wish};
use crate::base::look::spoken;

/// A note on some lines, written beside them and collected in the prompt.
pub struct Noting {
    here: Entity<Here>,
    field: Entity<Field>,
    place: Option<String>,
    _held: Subscription,
}

/// The note was taken or given up, so nothing is chosen any more.
pub struct Noted;

impl EventEmitter<Noted> for Noting {}

fn words(place: &str, note: &str) -> String {
    match note.trim() {
        "" => format!("`{place}` "),
        note => format!("`{place}` {note}\n"),
    }
}

/// How the prompt names some lines of a file.
pub fn place_of(path: &str, from: u32, to: u32) -> String {
    if from == to {
        format!("{path}:{from}")
    } else {
        format!("{path}:{from}-{to}")
    }
}

impl Noting {
    pub fn new(here: &Entity<Here>, window: &Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| Field::new("What about it? ⇧-click takes more lines", cx).many(px(90.)));
        Self {
            here: here.clone(),
            _held: cx.subscribe_in(&field, window, |this: &mut Self, _, event, _, cx| match event {
                FieldEvent::Submit => this.add(cx),
                FieldEvent::Escape => this.drop(cx),
                _ => {}
            }),
            field,
            place: None,
        }
    }

    pub fn point(&mut self, place: String, window: &mut Window, cx: &mut Context<Self>) {
        self.place = Some(place);
        window.focus(&self.field.focus_handle(cx), cx);
        cx.notify();
    }

    pub fn drop(&mut self, cx: &mut Context<Self>) {
        if self.place.take().is_some() {
            self.field.update(cx, |f, cx| f.set("", cx));
            cx.emit(Noted);
            cx.notify();
        }
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let Some(place) = &self.place else { return };
        let words = words(place, self.field.read(cx).text());
        self.here.update(cx, |_, cx| cx.emit(Wish::Tell(News::Words(words))));
        self.drop(cx);
    }
}

impl Render for Noting {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let Some(place) = self.place.clone() else {
            return div();
        };
        let add = button("note-add", "Add to prompt", Kind::Primary, cx).on_click(cx.listener(|this, _, _, cx| {
            this.add(cx);
        }));
        let close = icon_button("note-close", Icon::Close, "Close (esc)", cx)
            .on_click(cx.listener(|this, _, _, cx| this.drop(cx)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(7.))
            .p(px(10.))
            .border_t_1()
            .border_color(t.border)
            .bg(t.sidebar)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .child(div().flex_1().min_w_0().truncate().text_color(t.muted).child(place))
                    .child(close),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(8.))
                    .child(spoken(&self.field, &self.here, cx).flex_1().min_w_0())
                    .child(add),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_names_its_lines() {
        assert_eq!(words(&place_of("a/b.rs", 3, 7), " Why? "), "`a/b.rs:3-7` Why?\n");
        assert_eq!(words(&place_of("a/b.rs", 3, 3), ""), "`a/b.rs:3` ");
    }
}
