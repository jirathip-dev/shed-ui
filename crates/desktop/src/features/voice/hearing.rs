use std::path::PathBuf;
use std::time::Instant;

use gpui::{Context, Entity, Modifiers, WeakEntity, Window};
use shed_ui_core::{Reply, WriteCall};
use shed_ui_kit::{Field, Hold};

use super::said::Said;
use super::{Down, Goal, Hearing, Stage, Voice, Way};
use crate::base::helper::Helper;
use crate::base::here::{News, fresh};
use crate::base::part::Asks;

const NAME: &str = "Dictation.wav";

fn tape() -> Result<PathBuf, String> {
    let folder = std::env::temp_dir().join(format!("shed-ui-voice-{}-{}", std::process::id(), fresh()));
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    Ok(folder.join(NAME))
}

impl Drop for Hearing {
    fn drop(&mut self) {
        if let Some(folder) = self.tape.as_ref().and_then(|t| t.parent()) {
            std::fs::remove_dir_all(folder).ok();
        }
    }
}

impl Voice {
    fn goal(&self, window: &Window, cx: &Context<Self>) -> Option<Goal> {
        let prompt = self.here.read(cx).prompt;
        let field = Field::focused(window, cx).filter(|f| Some(f.entity_id()) != prompt && !f.read(cx).secret);
        match field {
            Some(field) => Some(Goal::Field(field.downgrade())),
            None => (!self.on_page(cx)).then_some(Goal::Prompt),
        }
    }

    pub(super) fn key_down(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.down.is_some() {
            return;
        }
        let began = self.hearing.is_none();
        self.dictate(window, cx);
        self.down = Some(Down {
            since: Instant::now(),
            keys: window.modifiers(),
            began: began && self.hearing.is_some(),
        });
    }

    pub(super) fn key_up(&mut self, now: Option<Modifiers>, cx: &mut Context<Self>) {
        let gone = |down: &Down| now.is_none_or(|now| !down.keys.is_subset_of(&now));
        let Some(down) = self.down.take_if(|down| gone(down)) else {
            return;
        };
        if down.began && self.own.press.ends(down.since.elapsed()) {
            self.stop_hearing(false);
            cx.notify();
        }
    }

    pub(super) fn dictate(&mut self, window: &Window, cx: &mut Context<Self>) {
        let goal = self.goal(window, cx);
        self.toggle(goal, window, cx);
    }

    pub(super) fn toggle(&mut self, goal: Option<Goal>, window: &Window, cx: &mut Context<Self>) {
        if !self.own.dictation {
            return;
        }
        if self.hearing.is_some() {
            self.stop_hearing(false);
            cx.notify();
        } else if let Some(goal) = goal {
            self.begin(goal, window, cx);
        }
    }

    pub(super) fn begin(&mut self, goal: Goal, window: &Window, cx: &mut Context<Self>) {
        self.hush(cx);
        let near = match self.own.way {
            Way::Near => true,
            Way::Service => false,
            Way::Sound => !matches!(goal, Goal::Prompt),
        };
        let tape = match (!near).then(tape).transpose() {
            Ok(tape) => tape,
            Err(why) => return self.notice(why, true, cx),
        };
        let to = tape.as_ref().map(|t| t.display().to_string());
        let ids: Vec<&str> = self.own.microphones.iter().map(|m| m.id.as_str()).collect();
        let ids = ids.join("\n");
        let mut words = match &to {
            Some(to) => vec!["record", "--to", to],
            None => vec!["listen", "--language", &self.own.language],
        };
        if !ids.is_empty() {
            words.extend(["--microphones", &ids]);
        }
        let (helper, said) = match Helper::start("voice", &words) {
            Ok(started) => started,
            Err(why) => return self.notice(why, true, cx),
        };
        let id = fresh();
        let held = match &goal {
            Goal::Prompt => {
                self.hold(Some(String::new()), cx);
                None
            }
            Goal::Field(field) => field.upgrade().map(|field| {
                field.update(cx, |f, _| f.hold = Hold::Held);
                cx.observe(&field, move |this, field, cx| this.field_said(id, &field, cx))
            }),
            Goal::Trial => {
                self.tried = Some(String::new());
                None
            }
        };
        self.hearing = Some(Hearing {
            id,
            helper,
            goal,
            tape,
            stage: Stage::Starting,
            text: String::new(),
            level: 0.,
            send: false,
            over: false,
            _held: held,
        });
        Self::follow(said, window, cx, move |this, said, window, cx| {
            this.heard(id, said, window, cx);
        });
        if near {
            self.hint(id, window, cx);
        }
        cx.notify();
    }

    fn hint(&self, id: u64, window: &Window, cx: &Context<Self>) {
        let then = move |this: &mut Self, reply, _: &mut Window, _: &mut Context<Self>| {
            let hearing = this.hearing.as_mut().filter(|h| h.id == id);
            if let (Reply::Names { names }, Some(hearing)) = (reply, hearing) {
                hearing.helper.order(&serde_json::Value::from(names).to_string());
            }
        };
        self.ask_or(WriteCall::Words, window, cx, then, |_, _, _, _| ());
    }

    fn field_said(&mut self, id: u64, field: &Entity<Field>, cx: &mut Context<Self>) {
        if self.hearing.as_ref().is_none_or(|h| h.id != id) {
            return;
        }
        match field.read(cx).hold {
            Hold::Sent => self.stop_hearing(true),
            Hold::Dropped => self.drop_hearing(cx),
            Hold::Held | Hold::Free => {}
        }
        cx.notify();
    }

    pub(super) fn stop_hearing(&mut self, send: bool) {
        if let Some(hearing) = &mut self.hearing {
            hearing.send |= send;
            hearing.stage = Stage::Finishing;
            hearing.helper.finish();
        }
    }

    fn heard(&mut self, id: u64, said: Said, window: &Window, cx: &mut Context<Self>) {
        let Some(hearing) = self.hearing.as_mut().filter(|h| h.id == id) else {
            return;
        };
        match said.kind.as_str() {
            "loading" if hearing.stage == Stage::Starting => hearing.stage = Stage::Loading,
            "listening" if hearing.stage != Stage::Finishing => hearing.stage = Stage::Listening,
            "level" => hearing.level = said.amount,
            "text" => {
                hearing.text.clone_from(&said.text);
                if matches!(hearing.goal, Goal::Prompt) {
                    self.hold(Some(said.text), cx);
                }
            }
            "failed" => {
                self.finish(false, window, cx);
                self.notice(said.text, true, cx);
            }
            "ended" if !hearing.over => {
                self.finish(false, window, cx);
                self.notice("Dictation stopped. It needs macOS 26 or later.", true, cx);
            }
            "done" => {
                (hearing.over, hearing.stage) = (true, Stage::Finishing);
                match hearing.tape.clone() {
                    Some(tape) => self.send_tape(id, tape, window, cx),
                    None => self.finish(true, window, cx),
                }
            }
            _ => {}
        }
    }

    fn send_tape(&self, id: u64, tape: PathBuf, window: &Window, cx: &Context<Self>) {
        let session = self.here.read(cx).session.clone();
        let sound = self.own.way == Way::Sound;
        let language = self.own.language.clone();
        let work = cx.background_executor().spawn(async move {
            let session = session.ok_or("The service is not running yet")?;
            let bytes = std::fs::read(&tape).map_err(|e| e.to_string())?;
            let upload = session.upload(NAME, bytes).await.map_err(|e| e.to_string())?;
            if sound {
                return Ok(upload);
            }
            match session.call(WriteCall::Hear { upload, language }) {
                Ok(Reply::Text { text }) => Ok(text),
                Ok(_) => Err("The service gave no text".to_owned()),
                Err(why) => Err(why.to_string()),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let done = work.await;
            this.update_in(cx, |this, window, cx| {
                let Some(hearing) = this.hearing.as_mut().filter(|h| h.id == id) else {
                    return;
                };
                match done {
                    Ok(upload) if sound => {
                        let send = hearing.send;
                        this.forget(cx);
                        this.tell_all(News::Kept(NAME.into(), upload), cx);
                        if send {
                            this.tell_all(News::Send, cx);
                        }
                    }
                    Ok(text) => {
                        hearing.text.clone_from(&text);
                        if matches!(hearing.goal, Goal::Prompt) {
                            this.hold(Some(text), cx);
                        }
                        this.finish(true, window, cx);
                    }
                    Err(why) => {
                        this.finish(false, window, cx);
                        this.notice(why, true, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn finish(&mut self, whole: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(mut hearing) = self.hearing.take() else {
            return;
        };
        let (text, send) = (std::mem::take(&mut hearing.text), hearing.send && whole);
        match &hearing.goal {
            Goal::Prompt => {
                self.tell_all(News::Heard, cx);
                if send {
                    self.tell_all(News::Send, cx);
                }
            }
            Goal::Field(field) => {
                let there = field.update(cx, |field, cx| {
                    field.hold = Hold::Free;
                    field.put(&text, cx);
                    if send {
                        field.submit(cx);
                    }
                });
                match there {
                    Err(_) if !text.is_empty() => self.tell_all(News::Words(text.clone()), cx),
                    Ok(()) if !send && !text.is_empty() => self.tidy(field, text.clone(), window, cx),
                    _ => {}
                }
            }
            Goal::Trial => self.tried = Some(text.clone()),
        }
        if whole && text.is_empty() && !send {
            self.notice("Nothing was heard", false, cx);
        }
        cx.notify();
    }

    fn tidy(&self, field: &WeakEntity<Field>, heard: String, window: &Window, cx: &Context<Self>) {
        let before = field.read_with(cx, |f, _| f.text().to_owned()).unwrap_or_default();
        let before = before.split(&heard).next().unwrap_or_default().to_owned();
        let (field, text) = (field.clone(), heard.clone());
        let then = move |_: &mut Self, reply, _: &mut Window, cx: &mut Context<Self>| {
            let Reply::Text { text } = reply else { return };
            let put = |field: &mut Field, cx: &mut Context<Field>| {
                if let Some(at) = field.text().rfind(&heard).filter(|_| text != heard) {
                    field.replace(at..at + heard.len(), &text, cx);
                }
            };
            field.update(cx, put).ok();
        };
        self.ask_or(WriteCall::Tidy { text, before }, window, cx, then, |_, _, _, _| ());
    }

    fn hold(&self, heard: Option<String>, cx: &mut Context<Self>) {
        self.here.update(cx, |here, cx| {
            here.heard = heard;
            cx.notify();
        });
    }

    pub(super) fn drop_hearing(&mut self, cx: &mut Context<Self>) {
        if let Some(Goal::Field(field)) = self.hearing.take().map(|h| h.goal.clone()) {
            field.update(cx, |f, _| f.hold = Hold::Free).ok();
        }
    }

    pub(super) fn forget(&mut self, cx: &mut Context<Self>) {
        self.drop_hearing(cx);
        self.hold(None, cx);
        cx.notify();
    }
}
