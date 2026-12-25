use gpui::prelude::*;
use gpui::{Context, Div, Entity, Focusable as _, Subscription, Window, px};
use shed_ui_core::timeline::Row;
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, Theme, button, icon_button, matches, seek};

use super::Chat;
use crate::base::here::News;
use crate::base::look::search_bar;
use crate::base::part::Asks;

/// The search inside the open thread.
pub struct Find {
    field: Entity<Field>,
    hits: Vec<usize>,
    at: usize,
    folds: std::collections::BTreeSet<u64>,
    _held: Subscription,
}

fn count(row: &Row, word: &str) -> usize {
    match row {
        Row::User { text, .. } | Row::Assistant { text, .. } | Row::Note { text, .. } => matches(text, word).len(),
        Row::Plan { steps, .. } => steps.iter().map(|s| matches(&s.text, word).len()).sum(),
        Row::Sketch { sketch, .. } => matches(&sketch.title, word).len() + matches(&sketch.words, word).len(),
        Row::Applet { applet, .. } => matches(&applet.title, word).len(),
        Row::Chart { chart, .. } => matches(&chart.title, word).len(),
        Row::Board { board, .. } => matches(&board.title, word).len(),
        Row::Worked { .. } | Row::Tools { .. } => 0,
    }
}

impl Chat {
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.thread_id(cx).is_none() {
            self.tell_all(News::Search, cx);
            return;
        }
        if self.find.is_none() {
            let field = cx.new(|cx| {
                let mut field = Field::new("Find in this thread", cx);
                field.choosing = true;
                field
            });
            let held = cx.subscribe_in(&field, window, |this, _, event, _, cx| match event {
                FieldEvent::Changed => {
                    this.find_again(cx);
                    this.find_step(None, cx);
                }
                FieldEvent::Submit => this.find_step(Some(true), cx),
                FieldEvent::Move(down) => this.find_step(Some(*down), cx),
                FieldEvent::Escape => this.close_find(cx),
                FieldEvent::Focused | FieldEvent::Files | FieldEvent::Take => {}
            });
            let folds = self.folds.clone();
            self.find = Some(Find {
                field,
                hits: Vec::new(),
                at: 0,
                folds,
                _held: held,
            });
            self.rerow(cx);
            self.unfold_work(cx);
        }
        if let Some(find) = &self.find {
            let handle = find.field.focus_handle(cx);
            find.field.update(cx, Field::select_all);
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    pub(super) fn find_again(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let word = find.field.read(cx).text().to_owned();
        let rows = self.rows.iter().enumerate();
        find.hits = rows
            .flat_map(|(i, row)| std::iter::repeat_n(i, count(row, &word)))
            .collect();
        find.at = find.at.min(find.hits.len().saturating_sub(1));
        seek(&word, self.window, cx);
    }

    fn find_step(&mut self, down: Option<bool>, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let all = find.hits.len();
        if all == 0 {
            cx.notify();
            return;
        }
        find.at = match down {
            None => 0,
            Some(true) => (find.at + 1) % all,
            Some(false) => (find.at + all - 1) % all,
        };
        if let Some(row) = find.hits.get(find.at) {
            self.list.scroll_to_reveal_item(*row);
        }
        cx.notify();
    }

    pub(super) fn end_find(&mut self, cx: &mut Context<Self>) {
        if let Some(find) = self.find.take() {
            self.folds = find.folds;
            self.rerow(cx);
            seek("", self.window, cx);
        }
    }

    pub(super) fn close_find(&mut self, cx: &mut Context<Self>) {
        self.end_find(cx);
        self.tell_all(News::Prompt, cx);
        cx.notify();
    }

    pub(super) fn find_view(&self, cx: &Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let find = self.find.as_ref()?;
        let step = |down: bool, cx: &Context<Self>| {
            let (glyph, name) = if down {
                (Icon::Down, "Next match")
            } else {
                (Icon::Up, "Previous match")
            };
            icon_button(name, glyph, name, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.find_step(Some(down), cx)))
        };
        let done =
            button("find-close", "Done", Kind::Ghost, cx).on_click(cx.listener(|this, _, _, cx| this.close_find(cx)));
        let buttons = [step(false, cx), step(true, cx), done];
        let count = match (find.hits.len(), find.field.read(cx).text().is_empty()) {
            (_, true) => String::new(),
            (0, false) => "Nothing found".into(),
            (all, false) => format!("{} of {all}", find.at + 1),
        };
        let bar = search_bar(&find.field, count, buttons, cx)
            .pt(px(8.))
            .border_b_1()
            .border_color(t.border);
        Some(bar)
    }
}
