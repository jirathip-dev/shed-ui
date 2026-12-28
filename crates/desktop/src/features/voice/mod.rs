mod hearing;
mod page;
mod reading;
mod said;
mod view;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, Modifiers, Subscription, WeakEntity, Window, actions};
use serde::{Deserialize, Serialize};
use shed_ui_core::{Glyph, Speech};
use shed_ui_kit::{Field, Icon};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::base::feature::{Feature, Key, Offer, Page};
use crate::base::helper::{Helper, follow};
use crate::base::here::{Here, News};
use crate::base::part::{Asks, Part, Slot, on, open};
use said::{Named, Said, named};

const ID: &str = "voice";
const PLACE: &str = "app/voice";
const PACES: [f32; 5] = [0.75, 1., 1.25, 1.5, 2.];

actions!(voice, [Dictate]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<Dictate>("dictate", "Dictate", "cmd-shift-d", 4)],
    offers: &[Offer::new::<Dictate>("Dictate", Icon::Mic, 5)],
    pages: &[Page::new("Dictation", Glyph::Chat, PLACE, 4)
        .about("Speak instead of typing, and have replies read to you")
        .words("voice microphone language read aloud speed")],
    ..Feature::new(open::<Voice>)
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Way {
    #[default]
    Near,
    Service,
    Sound,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Press {
    #[default]
    Auto,
    Hold,
    Toggle,
}

impl Press {
    const fn ends(self, held: Duration) -> bool {
        match self {
            Self::Auto => held.as_millis() > 500,
            Self::Hold => true,
            Self::Toggle => false,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Own {
    dictation: bool,
    language: String,
    way: Way,
    press: Press,
    microphones: Vec<Named>,
    pace: f32,
}

impl Default for Own {
    fn default() -> Self {
        Self {
            dictation: true,
            language: String::new(),
            way: Way::Near,
            press: Press::Auto,
            microphones: Vec::new(),
            pace: 1.,
        }
    }
}

impl Own {
    fn prefer(&mut self, microphone: Named) {
        self.microphones.retain(|m| m.id != microphone.id);
        self.microphones.insert(0, microphone);
    }
}

#[derive(Clone)]
enum Goal {
    Prompt,
    Field(WeakEntity<Field>),
    Trial,
}

struct Down {
    since: Instant,
    keys: Modifiers,
    began: bool,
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
    goal: Goal,
    tape: Option<PathBuf>,
    stage: Stage,
    text: String,
    level: f32,
    send: bool,
    over: bool,
    _held: Option<Subscription>,
}

struct Reading {
    id: u64,
    helper: Helper,
    item: u64,
    done: f32,
    paused: bool,
    speech: Speech,
}

/// What the microphone hears and what is read out.
pub struct Voice {
    here: Entity<Here>,
    own: Own,
    hearing: Option<Hearing>,
    reading: Option<Reading>,
    down: Option<Down>,
    tried: Option<String>,
    languages: Vec<Named>,
    connected: Vec<Named>,
}

impl Asks for Voice {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Voice {
    fn new(here: Entity<Here>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let own: Own = here.read(cx).prefs.own(ID);
        here.update(cx, |here, _| here.dictates = own.dictation);
        Self {
            here,
            own,
            hearing: None,
            reading: None,
            down: None,
            tried: None,
            languages: Vec::new(),
            connected: Vec::new(),
        }
    }

    fn fills(slot: &Slot) -> bool {
        match slot {
            Slot::Page(place) => place == PLACE,
            Slot::AbovePrompt | Slot::PromptTop | Slot::PromptTool | Slot::Over | Slot::Message(..) => true,
            _ => false,
        }
    }

    fn slot(&mut self, slot: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match slot {
            Slot::AbovePrompt => self.player(cx)?.into_any_element(),
            Slot::PromptTop => self.prompt_view(cx)?.into_any_element(),
            Slot::Over => self.over(cx)?.into_any_element(),
            Slot::PromptTool => self.mic_button(cx)?.into_any_element(),
            Slot::Message(item, text) => self.read_button(*item, text.clone(), cx).into_any_element(),
            _ => self.page(cx).into_any_element(),
        })
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Prefs => {
                self.own = self.here.read(cx).prefs.own(ID);
                let on = self.own.dictation;
                self.here.update(cx, |here, _| here.dictates = on);
            }
            News::Active => self.down = None,
            News::Leaving => {
                self.drop_hearing(cx);
                self.hush(cx);
            }
            News::Pressed(name, at) => self.read_on(name, *at),
            News::ReadFrom(name, at) => self.read_from(name, *at, window, cx),
            News::Entered if self.here.read(cx).page_place() == Some(PLACE) => Self::load(window, cx),
            News::Finish => self.stop_hearing(true),
            News::Forget => self.forget(cx),
            News::Dictate(field) => self.toggle(Some(Goal::Field(field.clone())), window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let (keys, other) = (this.clone(), this.clone());
        on::<_, Dictate>(root, this, |this, window, cx| this.key_down(window, cx))
            .on_modifiers_changed(move |event, _, cx| {
                keys.update(cx, |this, cx| this.key_up(Some(event.modifiers), cx));
            })
            .on_key_up(move |_, _, cx| other.update(cx, |this, cx| this.key_up(None, cx)))
    }
}

impl Voice {
    fn set(&mut self, change: impl FnOnce(&mut Own), cx: &mut Context<Self>) {
        change(&mut self.own);
        self.remember(ID, &self.own, cx);
    }

    fn follow(
        said: UnboundedReceiver<Said>,
        window: &Window,
        cx: &Context<Self>,
        mut take: impl FnMut(&mut Self, Said, &mut Window, &mut Context<Self>) + 'static,
    ) {
        follow(said, window, cx, move |this, said, window, cx| {
            let said = said.unwrap_or_else(|| Said {
                kind: "ended".into(),
                ..Said::default()
            });
            take(this, said, window, cx);
        });
    }

    fn load(window: &Window, cx: &Context<Self>) {
        let asked = cx
            .background_executor()
            .spawn(async move { (named("languages"), named("microphones")) });
        cx.spawn_in(window, async move |this, cx| {
            let (languages, connected) = asked.await;
            this.update(cx, |this, cx| {
                (this.languages, this.connected) = (languages, connected);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_that_is_picked_goes_first() {
        let named = |id: &str| Named {
            id: id.into(),
            name: id.to_uppercase(),
        };
        let mut own = Own::default();
        for id in ["a", "b", "a"] {
            own.prefer(named(id));
        }
        let ids: Vec<&str> = own.microphones.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn letting_go_stops_only_what_a_held_key_began() {
        let short = Duration::from_millis(100);
        let long = Duration::from_millis(900);
        assert!(!Press::Auto.ends(short) && Press::Auto.ends(long));
        assert!(Press::Hold.ends(short) && !Press::Toggle.ends(long));
    }
}
