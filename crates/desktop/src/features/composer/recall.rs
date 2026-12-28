use std::collections::BTreeSet;

use gpui::prelude::*;
use gpui::{App, Context, Div, Window, div, px};
use serde::{Deserialize, Serialize};
use shed_ui_core::timeline::{Noise, Row};
use shed_ui_kit::{Icon, Side, Theme, icon, icon_button, item, menu, menu_label, popover};

use super::Composer;
use super::attach::Attached;
use crate::base::here::fresh;
use crate::base::part::Asks;

const ROOM: usize = 100;

/// A prompt put aside for later.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stashed {
    pub text: String,
    /// The name of each file and what the service calls it.
    pub files: Vec<(String, String)>,
}

impl Stashed {
    fn title(&self) -> String {
        let line = self.text.lines().find(|l| !l.trim().is_empty());
        let named = || self.files.first().map(|(name, _)| name.as_str());
        line.or_else(named).unwrap_or("Empty").to_owned()
    }
}

fn take_one(stash: &mut Vec<Stashed>, wanted: &Stashed) -> Option<Stashed> {
    let at = stash.iter().position(|kept| kept == wanted)?;
    Some(stash.remove(at))
}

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

    pub(super) fn stash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().to_owned();
        if text.trim().is_empty() && self.attached.is_empty() {
            match self.own.stash.len() {
                0 => self.notice("Nothing is stashed. ⌘S puts a prompt aside.", false, cx),
                1 => self.unstash(0, window, cx),
                _ => self.toggle_menu("stash", cx),
            }
            return;
        }
        if self.attached.iter().any(|a| a.upload.is_none()) {
            self.notice("Wait until the attachments are ready", true, cx);
            return;
        }
        let files = std::mem::take(&mut self.attached);
        let files = files.into_iter().filter_map(|a| Some((a.name, a.upload?))).collect();
        let put = |stash: &mut Vec<Stashed>| {
            stash.insert(0, Stashed { text, files });
            stash.truncate(ROOM);
        };
        self.change_stash(put, cx);
        self.field.update(cx, |c, cx| c.set("", cx));
        self.notice("Put aside. ⌘S in an empty prompt brings it back.", false, cx);
    }

    pub(super) fn begin(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.attached.iter().any(|a| a.upload.is_none()) {
            let (text, files) = (words.to_owned(), Vec::new());
            self.change_stash(|stash| stash.insert(0, Stashed { text, files }), cx);
            self.notice(
                "The message here still gets its files, so your words are put aside. ⌘S",
                false,
                cx,
            );
            return;
        }
        if !self.field.read(cx).text().trim().is_empty() || !self.attached.is_empty() {
            self.stash(window, cx);
        }
        self.field.update(cx, |c, cx| c.set(words, cx));
        self.focus(window, cx);
    }

    fn unstash(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        let Some(wanted) = self.own.stash.get(at).cloned() else {
            return;
        };
        let Some(kept) = self.change_stash(|stash| take_one(stash, &wanted), cx) else {
            return;
        };
        for (name, upload) in kept.files {
            let id = fresh();
            self.attached.push(Attached::known(id, name, upload));
        }
        self.add_words(&kept.text, window, cx);
    }

    pub(super) fn stash_button(&self, cx: &Context<Self>) -> Option<Div> {
        let count = self.own.stash.len();
        if count == 0 {
            return None;
        }
        let t = Theme::of(cx);
        let trigger = icon_button("stash", Icon::Stash, format!("{count} put aside (⌘S)"), cx)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("stash", cx)));
        let open = self.menu("stash", cx);
        let body = open.then(|| {
            let rows = self.own.stash.iter().enumerate().map(|(i, kept)| {
                let gone = kept.clone();
                let drop = icon_button(("drop-stash", i), Icon::Trash, "Delete", cx)
                    .size(px(20.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.change_stash(|stash| drop(take_one(stash, &gone)), cx);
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
