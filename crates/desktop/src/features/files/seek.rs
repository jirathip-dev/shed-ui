use gpui::prelude::*;
use gpui::{Context, Window};
use shed_ui_core::face::is_text;
use shed_ui_kit::matches;

use super::Files;
use super::reading::Reading;
use crate::base::noting::{Noting, place_of};
use crate::base::seeking::{Seeking, Sought};

impl Files {
    pub(super) fn close_file(&mut self, cx: &mut Context<Self>) {
        (self.file, self.seeking, self.later) = (None, None, None);
        self.note.update(cx, Noting::drop);
        cx.notify();
    }

    pub(super) fn read_on(&mut self, file: Reading, cx: &mut Context<Self>) {
        self.close_file(cx);
        self.file = Some(file);
    }

    pub(super) fn pick_line(&mut self, at: usize, more: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = &self.file else { return };
        let from = self.picked.filter(|_| more).map_or(at, |(from, _)| from);
        self.picked = Some((from, at));
        let number = |i: usize| u32::try_from(i).map_or(u32::MAX, |n| n.saturating_add(1));
        let place = place_of(&file.path, number(from.min(at)), number(from.max(at)));
        self.note.update(cx, |note, cx| note.point(place, window, cx));
        cx.notify();
    }

    pub(super) fn seek_word(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.file.as_mut().filter(|f| f.editor.is_none() && is_text(&f.path)) else {
            return;
        };
        (file.prose, file.peek) = (None, None);
        if self.seeking.is_none() {
            let seeking = cx.new(|cx| Seeking::new(window, cx));
            let held = cx.subscribe(&seeking, |this, seeking, event, cx| match event {
                Sought::Word => {
                    let word = seeking.read(cx).word(cx);
                    let lines = this.file.iter().flat_map(|f| f.lines.iter()).enumerate();
                    let times = |(i, line): (usize, &String)| std::iter::repeat_n(i, matches(line, &word).len());
                    let hits = lines.flat_map(times).collect();
                    seeking.update(cx, |s, cx| s.found(hits, cx));
                    this.reveal(cx);
                }
                Sought::Row => this.reveal(cx),
                Sought::Closed => {
                    this.seeking = None;
                    cx.notify();
                }
            });
            self.seeking = Some((seeking, held));
        }
        if let Some((seeking, _)) = &self.seeking {
            seeking.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    fn reveal(&mut self, cx: &mut Context<Self>) {
        let row = self.seeking.as_ref().and_then(|(s, _)| s.read(cx).row());
        if let (Some(row), Some(file)) = (row, &mut self.file) {
            file.show(row);
        }
        cx.notify();
    }
}
