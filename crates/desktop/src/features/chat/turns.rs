use gpui::{Context, ListOffset, px};
use shed_ui_core::timeline::Row;

use super::Chat;

fn next(rows: &[Row], at: usize, into: bool, down: bool) -> Option<usize> {
    let mut asked = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| matches!(r, Row::User { .. }))
        .map(|(i, _)| i);
    if down {
        asked.find(|i| *i > at)
    } else {
        asked.rfind(|i| *i < at || into && *i == at)
    }
}

impl Chat {
    pub(super) fn turn(&self, down: bool, cx: &mut Context<Self>) {
        let top = self.list.logical_scroll_top();
        let into = top.offset_in_item > px(1.);
        match next(&self.rows, top.item_ix, into, down) {
            Some(item_ix) => self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(0.),
            }),
            None if down => self.list.scroll_to_end(),
            None => {}
        }
        cx.notify();
    }
}

impl Chat {
    pub(super) fn reach(&mut self, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let Some((_, item)) = self.aim.clone().filter(|(t, _)| here.thread_id() == Some(t)) else {
            return;
        };
        if self.rows.is_empty() {
            return;
        }
        self.aim = None;
        if !self.rows.iter().any(|r| r.id() == item) {
            self.bare = true;
            self.rerow(cx);
            self.unfold_work(cx);
        }
        if let Some(item_ix) = self.rows.iter().position(|r| r.id() == item) {
            let offset_in_item = px(0.);
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item,
            });
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_from_prompt_to_prompt() {
        let user = || Row::User {
            id: 1,
            at: 0,
            text: String::new(),
            files: Vec::new(),
        };
        let other = || Row::Assistant {
            id: 2,
            text: String::new(),
        };
        let rows = [user(), other(), other(), user(), other()];
        assert_eq!(next(&rows, 0, false, true), Some(3));
        assert_eq!(next(&rows, 3, false, true), None);
        assert_eq!(next(&rows, 3, false, false), Some(0));
        assert_eq!(next(&rows, 3, true, false), Some(3));
        assert_eq!(next(&rows, 0, false, false), None);
    }
}
