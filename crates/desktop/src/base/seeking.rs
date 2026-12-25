use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Focusable as _, Subscription, Window, WindowId, px};
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, Theme, button, icon_button, seek};

use crate::base::look::search_bar;

/// Finding a word in a panel. Its owner says where the word is.
pub struct Seeking {
    field: Entity<Field>,
    hits: Vec<usize>,
    at: usize,
    window: WindowId,
    _held: Subscription,
}

/// What the owner of a search has to do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sought {
    Word,
    Row,
    Closed,
}

impl EventEmitter<Sought> for Seeking {}

impl Seeking {
    pub fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            let mut field = Field::new("Find here", cx);
            field.choosing = true;
            field
        });
        Self {
            window: window.window_handle().window_id(),
            _held: cx.subscribe_in(&field, window, |this: &mut Self, _, event, _, cx| match event {
                FieldEvent::Changed => this.look(cx),
                FieldEvent::Submit => this.step(true, cx),
                FieldEvent::Move(down) => this.step(*down, cx),
                FieldEvent::Escape => this.close(cx),
                FieldEvent::Focused | FieldEvent::Files | FieldEvent::Take => {}
            }),
            field,
            hits: Vec::new(),
            at: 0,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, Field::select_all);
        window.focus(&self.field.focus_handle(cx), cx);
    }

    pub fn word(&self, cx: &gpui::App) -> String {
        self.field.read(cx).text().to_owned()
    }

    /// The rows that have the word, once for each time it is there.
    pub fn found(&mut self, hits: Vec<usize>, cx: &mut Context<Self>) {
        self.at = self.at.min(hits.len().saturating_sub(1));
        self.hits = hits;
        cx.notify();
    }

    pub fn row(&self) -> Option<usize> {
        self.hits.get(self.at).copied()
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.at = 0;
        seek(&self.word(cx), self.window, cx);
        cx.emit(Sought::Word);
        cx.notify();
    }

    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let all = self.hits.len().max(1);
        self.at = (self.at + if down { 1 } else { all - 1 }) % all;
        cx.emit(Sought::Row);
        cx.notify();
    }

    fn close(&self, cx: &mut Context<Self>) {
        seek("", self.window, cx);
        cx.emit(Sought::Closed);
    }
}

impl Render for Seeking {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = match (self.hits.len(), self.field.read(cx).text().is_empty()) {
            (_, true) => String::new(),
            (0, false) => "Nothing found".into(),
            (all, false) => format!("{} of {all}", self.at + 1),
        };
        let up = icon_button("seek-up", Icon::Up, "Previous match", cx)
            .on_click(cx.listener(|this, _, _, cx| this.step(false, cx)));
        let down = icon_button("seek-down", Icon::Down, "Next match", cx)
            .on_click(cx.listener(|this, _, _, cx| this.step(true, cx)));
        let done = button("seek-done", "Done", Kind::Ghost, cx).on_click(cx.listener(|this, _, _, cx| this.close(cx)));
        search_bar(&self.field, count, [up, down, done], cx)
            .pt(px(8.))
            .border_b_1()
            .border_color(Theme::of(cx).border)
    }
}
