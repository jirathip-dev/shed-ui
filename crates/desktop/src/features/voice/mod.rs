mod helper;
mod view;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, Window, actions};
use serde::{Deserialize, Serialize};
use shed_ui_core::Glyph;
use shed_ui_core::markdown::spoken;
use shed_ui_kit::Icon;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::base::feature::{Feature, Key, Offer, Page};
use crate::base::here::{Here, News, fresh};
use crate::base::part::{Asks, Part, Slot, on, open};
use helper::{Helper, Language, Said, helper};

const ID: &str = "voice";
const PLACE: &str = "app/voice";
const PACES: [f32; 5] = [0.75, 1., 1.25, 1.5, 2.];

actions!(voice, [Dictate]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<Dictate>("dictate", "Dictate", "cmd-shift-d", 4)],
    offers: &[Offer::new::<Dictate>("Dictate", Icon::Mic, 5)],
    pages: &[Page::new("Voice", Glyph::Chat, PLACE, 4)],
    ..Feature::new(open::<Voice>)
};

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Own {
    dictation: bool,
    language: String,
    pace: f32,
}

impl Default for Own {
    fn default() -> Self {
        Self {
            dictation: true,
            language: String::new(),
            pace: 1.,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Starting,
    Loading,
    Listening,
    Finishing,
}

struct Hearing {
    id: u64,
    helper: Helper,
    stage: Stage,
    text: String,
    level: f32,
    send: bool,
}

struct Reading {
    id: u64,
    helper: Helper,
    item: u64,
    done: f32,
    paused: bool,
}

/// What the microphone hears and what is read out.
pub struct Voice {
    here: Entity<Here>,
    own: Own,
    hearing: Option<Hearing>,
    reading: Option<Reading>,
    languages: Vec<Language>,
}

impl Asks for Voice {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Voice {
    fn new(here: Entity<Here>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let own = here.read(cx).prefs.own(ID);
        Self {
            here,
            own,
            hearing: None,
            reading: None,
            languages: Vec::new(),
        }
    }

    fn fills(slot: &Slot) -> bool {
        match slot {
            Slot::Page(place) => place == PLACE,
            Slot::AbovePrompt | Slot::PromptTop | Slot::PromptTool | Slot::Message(..) => true,
            _ => false,
        }
    }

    fn slot(&mut self, slot: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match slot {
            Slot::AbovePrompt => self.player(cx)?.into_any_element(),
            Slot::PromptTop => self.hearing_view(cx)?.into_any_element(),
            Slot::PromptTool => self.mic_button(cx)?.into_any_element(),
            Slot::Message(item, text) => self.read_button(*item, text.clone(), cx).into_any_element(),
            _ => self.page(cx).into_any_element(),
        })
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => (self.hearing, self.reading) = (None, None),
            News::Entered if self.here.read(cx).page_place() == Some(PLACE) => self.load_languages(window, cx),
            News::Finish => self.stop_hearing(true),
            News::Forget => self.forget(cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, Dictate>(root, this, |this, window, cx| this.dictate(window, cx))
    }
}

impl Voice {
    fn set(&mut self, change: impl FnOnce(&mut Own), cx: &mut Context<Self>) {
        change(&mut self.own);
        self.remember(ID, &self.own, cx);
    }

    fn follow(
        mut said: UnboundedReceiver<Said>,
        window: &Window,
        cx: &Context<Self>,
        mut take: impl FnMut(&mut Self, Said, &mut Window, &mut Context<Self>) + 'static,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let next = said.recv().await;
                let last = next.is_none();
                let said = next.unwrap_or_else(|| Said {
                    kind: "ended".into(),
                    ..Said::default()
                });
                let kept = this.update_in(cx, |this, window, cx| {
                    take(this, said, window, cx);
                    cx.notify();
                });
                if last || kept.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn dictate(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.on_page(cx) || !self.own.dictation {
            return;
        }
        if self.hearing.is_some() {
            self.stop_hearing(false);
            cx.notify();
            return;
        }
        self.reading = None;
        let language = self.own.language.clone();
        let (helper, said) = match Helper::start(&["listen", "--language", &language]) {
            Ok(started) => started,
            Err(why) => return self.notice(why, true, cx),
        };
        let id = fresh();
        self.hearing = Some(Hearing {
            id,
            helper,
            stage: Stage::Starting,
            text: String::new(),
            level: 0.,
            send: false,
        });
        self.hold(Some(String::new()), cx);
        Self::follow(said, window, cx, move |this, said, _, cx| this.heard(id, said, cx));
        cx.notify();
    }

    fn stop_hearing(&mut self, send: bool) {
        if let Some(hearing) = &mut self.hearing {
            hearing.send |= send;
            hearing.stage = Stage::Finishing;
            hearing.helper.finish();
        }
    }

    fn heard(&mut self, id: u64, said: Said, cx: &mut Context<Self>) {
        let Some(hearing) = self.hearing.as_mut().filter(|h| h.id == id) else {
            return;
        };
        match said.kind.as_str() {
            "loading" if hearing.stage == Stage::Starting => hearing.stage = Stage::Loading,
            "listening" if hearing.stage != Stage::Finishing => hearing.stage = Stage::Listening,
            "level" => hearing.level = said.amount,
            "text" => {
                hearing.text.clone_from(&said.text);
                self.hold(Some(said.text), cx);
            }
            "failed" => {
                self.keep_heard(cx);
                self.notice(said.text, true, cx);
            }
            "ended" => {
                self.keep_heard(cx);
                self.notice("Dictation stopped. It needs macOS 26 or later.", true, cx);
            }
            "done" => {
                let (silent, send) = (hearing.text.is_empty(), hearing.send);
                self.keep_heard(cx);
                if send {
                    self.tell_all(News::Send, cx);
                } else if silent {
                    self.notice("Nothing was heard", false, cx);
                }
            }
            _ => {}
        }
    }

    fn keep_heard(&mut self, cx: &mut Context<Self>) {
        self.hearing = None;
        self.tell_all(News::Heard, cx);
    }

    fn hold(&self, heard: Option<String>, cx: &mut Context<Self>) {
        self.here.update(cx, |here, cx| {
            here.heard = heard;
            cx.notify();
        });
    }

    fn forget(&mut self, cx: &mut Context<Self>) {
        self.hearing = None;
        self.hold(None, cx);
    }

    fn read_out(&mut self, item: u64, text: &str, window: &Window, cx: &mut Context<Self>) {
        let same = self.reading.take().is_some_and(|r| r.item == item);
        cx.notify();
        if same {
            return;
        }
        let words = spoken(text);
        if words.is_empty() {
            return self.notice("There is only code in this message", false, cx);
        }
        let pace = self.own.pace.to_string();
        let (mut helper, said) = match Helper::start(&["speak", "--rate", &pace]) {
            Ok(started) => started,
            Err(why) => return self.notice(why, true, cx),
        };
        helper.order(&serde_json::Value::from(words).to_string());
        let id = fresh();
        self.reading = Some(Reading {
            id,
            helper,
            item,
            done: 0.,
            paused: false,
        });
        Self::follow(said, window, cx, move |this, said, _, cx| {
            let Some(reading) = this.reading.as_mut().filter(|r| r.id == id) else {
                return;
            };
            match said.kind.as_str() {
                "progress" => reading.done = said.amount,
                "done" => this.reading = None,
                "ended" => {
                    this.reading = None;
                    this.notice("Reading aloud stopped. It needs macOS 26 or later.", true, cx);
                }
                _ => {}
            }
        });
    }

    fn set_pace(&mut self, pace: f32, cx: &mut Context<Self>) {
        self.set(|own| own.pace = pace, cx);
        if let Some(reading) = &mut self.reading {
            reading.helper.order(&pace.to_string());
            if std::mem::take(&mut reading.paused) {
                reading.helper.order("resume");
            }
        }
    }

    fn load_languages(&self, window: &Window, cx: &Context<Self>) {
        if !self.languages.is_empty() {
            return;
        }
        let asked = cx.background_executor().spawn(async move {
            let out = helper(&["languages"]).ok()?.output().ok()?;
            serde_json::from_slice::<Vec<Language>>(&out.stdout).ok()
        });
        cx.spawn_in(window, async move |this, cx| {
            let known = asked.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.languages = known;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
