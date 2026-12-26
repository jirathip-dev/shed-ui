use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::{Flow, Kind, Mark, State, held, node};
use crate::hub::Hub;
use crate::own::text;
use crate::{Error, fail, now};

const LONGEST: Duration = Duration::from_hours(1);
const RETRY: [u64; 3] = [5 * 60, 20 * 60, 80 * 60];

fn before(marks: &[Mark]) -> Value {
    let told = |m: &Mark| {
        let begun = m.kind == Kind::Step && !m.done && m.due.is_none();
        let error = m.error.as_ref().filter(|_| m.done);
        let mut out = json!({"done": m.done, "value": m.value, "later": m.kind == Kind::Step});
        if let (Some(error), Some(out)) = (error, out.as_object_mut()) {
            out.insert("error".into(), json!(error));
        }
        (!begun).then_some((m.name.clone(), out))
    };
    Value::Object(marks.iter().filter_map(told).collect())
}

fn known<'a>(said: &'a Value, key: &str) -> Option<&'a str> {
    said.get(key).and_then(Value::as_str)
}

impl Flow {
    /// Stop until a person resumes it.
    pub fn pause(&mut self, why: impl Into<String>) {
        if self.state == State::Running {
            (self.state, self.why) = (State::Paused, why.into());
        }
    }

    fn close(&mut self, state: State) {
        if self.state == State::Running {
            self.state = state;
        }
    }

    fn step(&mut self, name: &str) -> &mut Mark {
        let at = self.marks.iter().position(|m| m.name == name).unwrap_or_else(|| {
            self.marks.push(Mark::new(name.to_owned(), Kind::Step, Value::Null));
            self.marks.len() - 1
        });
        #[expect(clippy::indexing_slicing, reason = "it was found or added just before")]
        &mut self.marks[at]
    }

    fn failed(&mut self, name: &str, why: &str, again: bool, retry: &[u64]) {
        let mark = self.step(name);
        mark.error = Some(why.to_owned());
        if !again {
            mark.done = true;
            return;
        }
        mark.due = retry.get(mark.tries).map(|wait| now() + wait);
        mark.tries += 1;
        if mark.due.is_none() {
            let why = why.lines().next().unwrap_or_default();
            self.pause(format!("{name}: {why}"));
        }
    }

    fn hear(&mut self, said: &Value, retry: &[u64]) -> bool {
        let value = || said.get("value").cloned().unwrap_or_default();
        if let Some(line) = known(said, "log") {
            self.write(line);
        } else if let Some(name) = known(said, "begin") {
            let mark = self.step(name);
            (mark.due, mark.at) = (None, now());
        } else if let Some(name) = known(said, "done") {
            self.step(name).finish(value());
        } else if let Some(name) = known(said, "fail") {
            self.failed(name, text(said, "why"), said.get("again") != Some(&json!(false)), retry);
        } else if let Some(name) = known(said, "open") {
            let kind = serde_json::from_value(said.get("kind").cloned().unwrap_or_default());
            let wants = said.get("wants").cloned().unwrap_or_default();
            self.marks
                .push(Mark::new(name.to_owned(), kind.unwrap_or(Kind::Wait), wants));
            return true;
        } else if let Some(name) = known(said, "leave") {
            if let Some(mark) = self.mark(name) {
                mark.left = true;
            }
        } else if let Some(title) = known(said, "title") {
            self.title = title.chars().take(200).collect();
        } else if let Some(subject) = known(said, "subject") {
            self.subject = Some(subject.to_owned());
        } else if let Some(tags) = said.get("tags").and_then(Value::as_array) {
            self.tags = tags.iter().filter_map(|t| t.as_str().map(str::to_owned)).collect();
        } else if let Some(why) = known(said, "stop") {
            why.clone_into(&mut self.why);
            self.close(State::Stopped);
        } else if let Some(result) = said.get("end") {
            self.result = result.clone();
            self.close(State::Done);
        } else if let Some(why) = known(said, "broke") {
            self.pause(why);
        } else if said.get("waits").is_some() && self.marks.iter().all(|m| m.done) {
            self.pause("The code waits for something that is no step of this run");
        }
        false
    }
}

impl Hub {
    /// Move a run on, now or when the one who does so already is ready.
    pub fn wake(self: &Arc<Self>, id: &str) {
        {
            let mut busy = held(&self.runs.busy);
            if let Some(again) = busy.get_mut(id) {
                *again = true;
                return;
            }
            busy.insert(id.to_owned(), false);
        }
        let (hub, id) = (Arc::clone(self), id.to_owned());
        std::thread::spawn(move || {
            loop {
                let on = hub.advance(&id).unwrap_or_else(|e| {
                    let pause = |flow: &mut Flow| {
                        flow.pause(e.0);
                        Ok(())
                    };
                    hub.with_flow(&id, pause).ok();
                    false
                });
                let mut busy = held(&hub.runs.busy);
                let again = busy.get_mut(&id).is_some_and(std::mem::take);
                if !on && !again {
                    busy.remove(&id);
                    hub.runs.ring();
                    break;
                }
            }
            hub.after_flow(&id);
        });
    }

    fn advance(self: &Arc<Self>, id: &str) -> Result<bool, Error> {
        let flow = self.flow(id)?;
        if flow.state != State::Running {
            self.stop_agents(&flow);
            return if flow.cleans && !flow.state.live() {
                self.clean(&flow).map(|()| false)
            } else {
                Ok(false)
            };
        }
        for mark in flow.marks.iter().filter(|m| !m.done) {
            if let Err(e) = self.tend(&flow, mark) {
                return self.with_flow(id, |f| {
                    if let Some(mark) = f.mark(&mark.name) {
                        mark.error = Some(e.0.clone());
                    }
                    f.pause(e.0);
                    Ok(false)
                });
            }
        }
        let flow = self.with_flow(id, |f| {
            f.runs = f.state == State::Running && (f.fresh || f.runs || !f.marks.iter().any(Mark::waits));
            f.fresh = false;
            Ok(f.clone())
        })?;
        if !flow.runs {
            return Ok(false);
        }
        let opened = self.run_code(&flow, "run", &json!(null));
        let fresh = self.with_flow(id, |f| {
            f.runs = false;
            Ok(f.fresh)
        })?;
        Ok(opened? || fresh)
    }

    pub(super) fn run_code(self: &Arc<Self>, flow: &Flow, what: &str, end: &Value) -> Result<bool, Error> {
        let store: Value = self.world().db.get("flow-store")?.unwrap_or_else(|| json!({}));
        let order = json!({
            "what": what, "id": flow.id, "given": flow.given, "marks": before(&flow.marks), "store": store, "end": end,
        });
        let retry = self.script(&flow.name).ok().and_then(|s| s.retry);
        let retry = retry.unwrap_or_else(|| RETRY.to_vec());
        let (mut opened, mut broke) = (false, None);
        let ran = node::run(
            &self.config.home,
            &self.flow_folder().join(&flow.code),
            order,
            LONGEST,
            |leash| {
                held(&self.runs.live).insert(flow.id.clone(), leash);
            },
            |said| {
                if let Some(done) = self.does(&said) {
                    if let Err(e) = done {
                        let write = |f: &mut Flow| {
                            f.write(&e.0);
                            Ok(())
                        };
                        self.with_flow(&flow.id, write).ok();
                    }
                    return;
                }
                if what == "end" {
                    broke = known(&said, "broke").map(str::to_owned).or(broke.take());
                    return;
                }
                let heard = self.with_flow(&flow.id, |f| Ok(f.hear(&said, &retry)));
                opened |= heard.unwrap_or(false);
            },
        );
        held(&self.runs.live).remove(&flow.id);
        ran?;
        broke.map_or(Ok(opened), fail)
    }

    fn does(self: &Arc<Self>, said: &Value) -> Option<Result<(), Error>> {
        let value = || said.get("value").cloned().unwrap_or_default();
        if let Some(name) = known(said, "start") {
            let given = said.get("given").cloned().unwrap_or_default();
            let key = known(said, "key").map(str::to_owned);
            Some(self.start_flow(name, given, key, None).map(drop))
        } else if let Some(name) = known(said, "signal") {
            Some(self.signal(name, text(said, "channel"), &value()))
        } else {
            Some(self.keep_word(known(said, "keep")?, value()))
        }
    }

    /// Change what workflows remember between runs.
    pub fn keep_word(&self, key: &str, value: Value) -> Result<(), Error> {
        let world = self.world();
        let mut all: serde_json::Map<String, Value> = world.db.get("flow-store")?.unwrap_or_default();
        if value.is_null() {
            all.remove(key);
        } else {
            all.insert(key.to_owned(), value);
        }
        world.db.set("flow-store", &all)
    }
}
