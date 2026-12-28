use std::collections::BTreeSet;

use gpui::prelude::*;
use gpui::{App, Context, Div, Window, div, px};
use shed_ui_core::timeline::{Noise, Row};
use shed_ui_kit::{Icon, Side, Theme, icon, icon_button, item, menu, menu_label, popover};

use super::Composer;
use super::attach::Attached;
use crate::base::here::fresh;
use crate::base::part::Asks;
use crate::base::stash::{Stashed, change_stash, put_aside, stashed, take_one};

const ROOM: usize = 100;

impl Composer {
    fn said_before(&self, cx: &App) -> Vec<String> {
        let rows = self.here.read(cx).rows(&BTreeSet::new(), Noise::Zen);
        let texts = rows.into_iter().rev().filter_map(|row| match row {
            Row::User { text, .. } if !text.is_empty() => Some(text),
            _ => None,
        });
        let mut texts: Vec<String> = texts.collect();
        texts.dedup();
        texts
    }

    pub(super) fn recall(&mut self, down: bool, cx: &mut Context<Self>) {
        let texts = self.said_before(cx);
        let next = match (self.recalled, down) {
            (None, true) => return,
            (None, false) => Some(0),
            (Some(at), false) => Some((at + 1).min(texts.len().saturating_sub(1))),
            (Some(at), true) => at.checked_sub(1),
        };
        let text = next.and_then(|at| texts.get(at)).cloned();
        self.recalled = next.filter(|_| text.is_some());
        self.field.update(cx, |c, cx| c.set(text.unwrap_or_default(), cx));
    }

    pub(super) fn check_recall(&mut self, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().to_owned();
        let same = |at: &usize| self.said_before(cx).get(*at) == Some(&text);
        self.recalled = self.recalled.filter(same);
        let on = text.is_empty() || self.recalled.is_some();
        self.field.update(cx, |c, _| c.recalling = on);
    }

    pub(super) fn stash(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let text = self.field.read(cx).text().to_owned();
        if text.trim().is_empty() && self.attached.is_empty() {
            match stashed(cx).len() {
                0 => self.notice("Nothing is stashed. ⌘S puts a prompt aside.", false, cx),
                1 => self.unstash(0, window, cx),
                _ => self.toggle_menu("stash", cx),
            }
            return true;
        }
        if let Some(why) = self.unready() {
            self.notice(why, true, cx);
            return false;
        }
        let holds = self.holds_key(&text);
        let files = self.attached.iter();
        let one = Stashed {
            files: files
                .filter_map(|a| Some((a.name.clone(), a.upload.clone()?)))
                .collect(),
            lost: Vec::new(),
            text,
        };
        let put = |stash: &mut Vec<Stashed>| {
            stash.insert(0, one);
            stash.truncate(ROOM);
        };
        change_stash(cx, put);
        self.attached.clear();
        self.field.update(cx, |c, cx| c.set("", cx));
        self.say_aside("Put aside. ⌘S in an empty prompt brings it back.", holds, cx);
        true
    }

    pub(super) fn begin(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.attached.iter().any(|a| a.upload.is_none()) {
            let words = Stashed {
                text: words.to_owned(),
                ..Stashed::default()
            };
            put_aside(words, cx);
            self.notice(
                "The message here still gets its files, so your words are put aside. ⌘S",
                false,
                cx,
            );
            return;
        }
        let written = !self.field.read(cx).text().trim().is_empty() || !self.attached.is_empty();
        if written && !self.stash(window, cx) {
            self.add_words(words, window, cx);
            return;
        }
        self.field.update(cx, |c, cx| c.set(words, cx));
        self.focus(window, cx);
    }

    fn unstash(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        let Some(wanted) = stashed(cx).get(at).cloned() else {
            return;
        };
        for (name, upload) in wanted.files.clone() {
            let id = fresh();
            self.attached.push(Attached::known(id, name, upload));
        }
        for (name, path) in &wanted.lost {
            self.attached.push(Attached::lost(fresh(), name.clone(), path));
        }
        self.add_words(&wanted.text, window, cx);
        self.write_down(cx);
        change_stash(cx, |stash| drop(take_one(stash, &wanted)));
    }

    pub(super) fn stash_button(&self, cx: &Context<Self>) -> Option<Div> {
        let count = stashed(cx).len();
        if count == 0 {
            return None;
        }
        let t = Theme::of(cx);
        let trigger = icon_button("stash", Icon::Stash, format!("{count} put aside (⌘S)"), cx)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("stash", cx)));
        let open = self.menu("stash", cx);
        let body = open.then(|| {
            let rows = stashed(cx).iter().enumerate().map(|(i, kept)| {
                let gone = kept.clone();
                let drop = icon_button(("drop-stash", i), Icon::Trash, "Delete", cx)
                    .size(px(20.))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        change_stash(cx, |stash| drop(take_one(stash, &gone)));
                        cx.notify();
                    }));
                item(("stashed", i), None, kept.title(), false, cx)
                    .when(!kept.files.is_empty(), |s| {
                        s.child(icon(Icon::Clip, 12., t.faint))
                            .child(div().text_color(t.faint).child(kept.files.len().to_string()))
                    })
                    .child(drop)
                    .on_click(cx.listener(move |this, _, window, cx| this.unstash(i, window, cx)))
            });
            let list = div()
                .id("stash-list")
                .flex()
                .flex_col()
                .max_h(px(320.))
                .overflow_y_scroll()
                .children(rows);
            let body = menu(360., cx).child(menu_label("Put aside", cx)).child(list);
            popover("stash-menu", Side::AboveLeft, body, self.closer("stash"), cx)
        });
        Some(div().relative().flex_none().child(trigger).children(body))
    }
}
