use gpui::{Context, SharedString, Window};
use shed_ui_core::{Body, Speech};
use shed_ui_kit::{point_away, point_out};

use super::said::Said;
use super::{Reading, Voice};
use crate::base::helper::Helper;
use crate::base::here::{News, fresh};
use crate::base::part::Asks;
use crate::base::text::answer;

impl Voice {
    pub(super) fn read_out(&mut self, item: u64, text: &str, window: &Window, cx: &mut Context<Self>) {
        let same = self.reading.as_ref().is_some_and(|r| r.item == item);
        self.hush(cx);
        if !same {
            self.read(item, text, window, cx);
        }
    }

    pub(super) fn read(&mut self, item: u64, text: &str, window: &Window, cx: &mut Context<Self>) {
        let speech = Speech::new(text);
        if speech.text.is_empty() {
            return self.notice("There is only code in this message", false, cx);
        }
        let pace = self.own.pace.to_string();
        let (mut helper, said) = match Helper::start("voice", &["speak", "--rate", &pace]) {
            Ok(started) => started,
            Err(why) => return self.notice(why, true, cx),
        };
        helper.order(&serde_json::Value::from(speech.text.as_str()).to_string());
        let id = fresh();
        self.reading = Some(Reading {
            id,
            helper,
            item,
            done: 0.,
            paused: false,
            speech,
        });
        self.tell_all(News::Along, cx);
        Self::follow(said, window, cx, move |this, said, window, cx| {
            if this.reading.as_ref().is_none_or(|r| r.id != id) {
                return;
            }
            match said.kind.as_str() {
                "word" => this.show_word(&said, window, cx),
                "done" => this.hush(cx),
                "ended" => {
                    this.hush(cx);
                    this.notice("Reading aloud stopped. It needs macOS 26 or later.", true, cx);
                }
                _ => {}
            }
        });
    }

    pub(super) fn hush(&mut self, cx: &mut Context<Self>) {
        self.reading = None;
        point_away(cx);
        cx.notify();
    }

    pub(super) fn show_word(&mut self, said: &Said, window: &Window, cx: &mut Context<Self>) {
        let Some(reading) = &mut self.reading else { return };
        reading.done = said.amount;
        if let Some(spot) = reading.speech.spot(said.at, said.long) {
            let name = format!("m{}-{}", reading.item, spot.place);
            let at = |n: u32| usize::try_from(n).unwrap_or_default();
            let range = at(spot.start)..at(spot.end);
            let item = reading.item;
            point_out(SharedString::from(name), range, window.window_handle().window_id(), cx);
            self.tell_all(News::Reading(item), cx);
        }
    }

    pub(super) fn read_from(&mut self, name: &str, at: usize, window: &Window, cx: &mut Context<Self>) {
        let Some((item, _)) = answer(name) else { return };
        let here = self.here.read(cx);
        let text = here.thread_id().zip(here.session.as_ref()).and_then(|(id, session)| {
            let store = session.store();
            let said = store.details.get(id)?.items.iter().find(|i| i.id == item)?;
            match &said.body {
                Body::Assistant { text } => Some(text.clone()),
                _ => None,
            }
        });
        if let Some(text) = text {
            self.hush(cx);
            self.read(item, &text, window, cx);
            self.read_on(name, at);
        }
    }

    pub(super) fn read_on(&mut self, name: &str, at: usize) {
        let Some((reading, (item, place))) = self.reading.as_mut().zip(answer(name)) else {
            return;
        };
        let at = u32::try_from(at).unwrap_or(u32::MAX);
        if item != reading.item {
            return;
        }
        if let Some(from) = reading.speech.word_at(place, at) {
            reading.helper.order(&format!("from {from}"));
            reading.paused = false;
        }
    }

    pub(super) fn set_pace(&mut self, pace: f32, cx: &mut Context<Self>) {
        self.set(|own| own.pace = pace, cx);
        if let Some(reading) = &mut self.reading {
            reading.helper.order(&pace.to_string());
            if std::mem::take(&mut reading.paused) {
                reading.helper.order("resume");
            }
        }
    }
}
