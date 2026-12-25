use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Focusable as _, Subscription, Window, div, px};
use shed_ui_core::Command;
use shed_ui_kit::{Field, FieldEvent, Kind, button};

use super::here::{Here, Wish};
use super::look::{boxed, cancel, feet, field, titled};
use super::part::{Asks, cover};

type Named = Rc<dyn Fn(String) -> Command>;

/// What a dialog with one field says.
#[derive(Clone, Copy)]
pub struct Words {
    pub title: &'static str,
    pub hint: &'static str,
    pub ok: &'static str,
}

impl Words {
    pub(crate) const fn rename(title: &'static str) -> Self {
        Self {
            title,
            hint: "Name",
            ok: "Rename",
        }
    }
}

/// A dialog that asks for one line, and closes when what it was asked for is done.
pub struct Naming {
    here: Entity<Here>,
    words: Words,
    line: Entity<Field>,
    call: Named,
    _held: Subscription,
}

impl Asks for Naming {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Naming {
    pub(crate) fn cover(
        here: &Entity<Here>,
        words: Words,
        now: &str,
        call: impl Fn(String) -> Command + 'static,
        window: &Window,
        cx: &mut App,
    ) {
        let line = field(words.hint, now, false, cx);
        let focus = line.focus_handle(cx);
        let view = cx.new(|cx| Self {
            here: here.clone(),
            words,
            call: Rc::new(call),
            _held: cx.subscribe_in(&line, window, |this: &mut Self, _, event, window, cx| match event {
                FieldEvent::Submit => this.done(window, cx),
                FieldEvent::Escape => this.wish(Wish::Dismiss, cx),
                _ => {}
            }),
            line,
        });
        cover(here, 420., &view, Some(focus), cx);
    }

    fn done(&self, window: &Window, cx: &mut Context<Self>) {
        let line = self.line.read(cx).text().to_owned();
        self.ask((self.call)(line), window, cx, |this, _, _, cx| {
            this.wish(Wish::Dismiss, cx);
        });
    }
}

impl Render for Naming {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        titled(self.words.title, &self.here, cx)
            .child(div().px(px(18.)).child(boxed(&self.line, cx)))
            .child(
                feet().child(cancel(&self.here, cx)).child(
                    button("naming-ok", self.words.ok, Kind::Primary, cx)
                        .on_click(cx.listener(|this, _, window, cx| this.done(window, cx))),
                ),
            )
    }
}
