use serde_json::{Map, Number, Value};
use shed_client::Calls as _;
use shed_client::proto::{AnswerAction, AnswerParams, Question, QuestionField};
use shed_ui_core::{Action, Approval, Arg, Event, Input, InputKind, Pick, Query, Questions, Status};

use crate::hub::{Hub, Live, World};
use crate::own::{Ask, FILL, choice};
use crate::{Error, fail, moment};

const PICK: &str = "pick:";
const NONE: &str = "none";
const OWN: [&str; 2] = ["_custom", "_note"];

fn key(field: &QuestionField) -> String {
    format!("field {}", field.id)
}

fn picks(field: &QuestionField) -> bool {
    matches!(field.kind.as_str(), "choice" | "choices")
}

fn name(field: &QuestionField) -> &str {
    field.title.as_deref().unwrap_or(&field.id)
}

fn single(q: &Question) -> Option<&QuestionField> {
    let mut others = q.fields.iter().filter(|f| f.kind != "choice");
    let mut choices = q.fields.iter().filter(|f| f.kind == "choice");
    let one = choices.next().filter(|_| choices.next().is_none())?;
    others.all(|f| f.kind == "text" && !f.required).then_some(one)
}

fn means(field: &QuestionField) -> Vec<String> {
    let said = field
        .options
        .iter()
        .filter_map(|o| Some((o, o.description.as_deref()?)));
    said.map(|(o, d)| format!("{}: {d}", o.title)).collect()
}

fn card(id: String, asking: u64, q: &Question) -> Approval {
    let mut lines: Vec<String> = q.title.iter().chain(&q.description).cloned().collect();
    let mut options = vec![choice("decline", "Do not answer", "reject_once")];
    if let Some(field) = single(q) {
        lines.extend(means(field));
        let all = field.options.iter().enumerate();
        options.extend(all.map(|(i, o)| choice(&format!("{PICK}{i}"), &o.title, "allow_always")));
        if q.fields.len() > 1 {
            options.push(choice(FILL, "Write an answer", "allow_once"));
        }
    } else {
        let asked = q.fields.iter().filter(|f| picks(f) || q.fields.len() == 1);
        lines.extend(asked.map(|f| f.description.clone().unwrap_or_else(|| name(f).to_owned())));
        options.push(choice(FILL, "Answer", "allow_once"));
    }
    Approval {
        id,
        asking,
        tool: q.message.trim().to_owned(),
        detail: lines.join("\n"),
        options,
        questions: questions(q),
    }
}

/// What the conversation says was asked: the questions themselves when there are several.
pub fn asked(q: &Question) -> String {
    let picks = q.fields.iter().filter(|f| !f.options.is_empty());
    let whole: Vec<&str> = picks.filter_map(|f| f.description.as_deref()).collect();
    if whole.len() < 2 {
        q.message.trim().to_owned()
    } else {
        whole.join(" ")
    }
}

fn own<'a>(field: &QuestionField, next: Option<&'a QuestionField>) -> Option<&'a QuestionField> {
    let beside = |n: &QuestionField| n.id.strip_prefix(&field.id).is_some_and(|end| OWN.contains(&end));
    let next = next.filter(|n| n.kind == "text" && !n.required && n.default.is_none() && picks(field) && beside(n))?;
    let asks = next.title.iter().chain(&next.description).any(|s| s.ends_with('?'));
    (!asks).then_some(next)
}

fn wording<'a>(q: &'a Question, field: &'a QuestionField, alone: bool) -> (&'a str, &'a str) {
    let title = field.title.as_deref().unwrap_or_default();
    let about = field.description.as_deref().unwrap_or_default();
    let longer = !about.is_empty() && title.chars().count() > about.chars().count();
    let asks = match (title.ends_with('?'), about.ends_with('?')) {
        (true, false) => true,
        (false, true) => false,
        _ if field.kind == "choice" && field.required => true,
        _ => longer && !field.id.starts_with("question_"),
    };
    if asks {
        (name(field), about)
    } else if !about.is_empty() {
        (about, title)
    } else if alone {
        (q.message.trim(), title)
    } else {
        (name(field), "")
    }
}

fn query(q: &Question, field: &QuestionField, next: Option<&QuestionField>) -> Query {
    let (own, choice) = (own(field, next), picks(field));
    let (text, label) = wording(q, field, q.fields.len() == 1 + usize::from(own.is_some()));
    let picks = field.options.iter().enumerate().map(|(i, o)| Pick {
        id: i.to_string(),
        name: o.title.clone(),
        about: o.description.clone().unwrap_or_default(),
    });
    Query {
        key: key(field),
        text: text.to_owned(),
        label: if label == text { String::new() } else { label.to_owned() },
        picks: picks.collect(),
        several: field.kind == "choices",
        needed: field.required,
        chosen: Some(input(field, false).value)
            .filter(|v| !choice || v != NONE)
            .unwrap_or_default(),
        own: own.map(key),
    }
}

fn questions(q: &Question) -> Option<Questions> {
    let plain = |f: &QuestionField| picks(f) || (f.kind == "text" && f.format.is_none() && f.schema.is_none());
    if q.fields.is_empty() || !q.fields.iter().all(plain) {
        return None;
    }
    let mut all = Vec::new();
    let mut fields = q.fields.iter().peekable();
    while let Some(field) = fields.next() {
        all.push(query(q, field, fields.peek().copied()));
        fields.next_if(|next| own(field, Some(next)).is_some());
    }
    let said = q.title.iter().chain(&q.description);
    let mut intro: Vec<&str> = said.map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    if all.iter().all(|query| query.text != q.message.trim()) {
        intro.insert(0, q.message.trim());
    }
    Some(Questions {
        intro: intro.join("\n"),
        line: Some(asked(q)).filter(|l| l != q.message.trim()).unwrap_or_default(),
        all,
    })
}

fn index(field: &QuestionField, value: &Value) -> Option<String> {
    let at = field.options.iter().position(|o| value == o.value.as_str())?;
    Some(at.to_string())
}

fn input(field: &QuestionField, alone: bool) -> Input {
    let kind = match field.kind.as_str() {
        "boolean" => InputKind::Switch,
        "choice" => InputKind::Choice,
        "choices" => InputKind::Many,
        _ if field.format.as_deref() == Some("password") => InputKind::Secret,
        "text" if alone => InputKind::Text,
        _ => InputKind::Line,
    };
    let about = field.description.clone().unwrap_or_default();
    let (label, hint) = if picks(field) {
        let label = if about.is_empty() { name(field) } else { &about };
        (label.to_owned(), means(field).join("\n"))
    } else {
        (name(field).to_owned(), about)
    };
    let mut input = Input::new(key(field), label, kind).hint(hint);
    let named = |(i, o): (usize, &shed_client::proto::QuestionOption)| shed_ui_core::Named {
        id: i.to_string(),
        name: o.title.clone(),
    };
    input.options = field.options.iter().enumerate().map(named).collect();
    let first = field.default.as_ref();
    input.value = match (kind, first) {
        (InputKind::Choice, _) => first.and_then(|v| index(field, v)).unwrap_or_else(|| NONE.into()),
        (InputKind::Many, Some(Value::Array(all))) => {
            let on: Vec<String> = all.iter().filter_map(|v| index(field, v)).collect();
            on.join(",")
        }
        (InputKind::Many, _) | (_, None) => String::new(),
        (_, Some(Value::String(text))) => text.clone(),
        (_, Some(other)) => other.to_string(),
    };
    if kind == InputKind::Choice && !field.required {
        input.options.push(shed_ui_core::Named {
            id: NONE.into(),
            name: "No answer".into(),
        });
    }
    input
}

fn form(thread: &str, (id, asking): (&str, u64), q: &Question) -> Action {
    let form = Action::new("Answer", "ask.fill").arg("thread", thread).arg("ask", id);
    let form = form.arg("asking", asking.to_string());
    let inputs = q.fields.iter().map(|f| input(f, q.fields.len() == 1));
    inputs.fold(form, Action::input)
}

fn value(field: &QuestionField, given: &str) -> Result<Option<Value>, Error> {
    let option = |i: &str| Some(Value::from(field.options.get(i.parse::<usize>().ok()?)?.value.clone()));
    let kept = given.trim();
    let wrong = |what: &str| Error(format!("“{}” takes {what}", name(field)));
    Ok(match field.kind.as_str() {
        "choice" => option(kept),
        "choices" => {
            let on: Vec<Value> = kept.split(',').filter_map(option).collect();
            (!on.is_empty()).then_some(Value::Array(on))
        }
        "boolean" => Some(Value::Bool(kept == "true")),
        _ if kept.is_empty() => None,
        "integer" => Some(kept.parse::<i64>().map_err(|_| wrong("a whole number"))?.into()),
        "number" => {
            let read = kept.parse::<Number>().map_err(|_| wrong("a number"))?;
            Some(Value::Number(read))
        }
        _ if field.schema.is_some() => {
            Some(serde_json::from_str(kept).unwrap_or_else(|_| Value::String(given.to_owned())))
        }
        _ => Some(Value::String(given.to_owned())),
    })
}

fn content(q: &Question, args: &[Arg]) -> Result<Map<String, Value>, Error> {
    let mut out = Map::new();
    for field in &q.fields {
        let key = key(field);
        let given = args.iter().rfind(|a| a.key == key).map_or("", |a| a.value.as_str());
        match value(field, given)? {
            Some(value) => {
                out.insert(field.id.clone(), value);
            }
            None if field.required => return fail(format!("Answer “{}” first", name(field))),
            None => {}
        }
    }
    Ok(out)
}

impl Live {
    fn add_question(&mut self, thread: &str, q: &Question) -> bool {
        let known = |a: &&mut Ask| a.question().is_some_and(|o| o.id == q.id);
        let old = self.asks.iter_mut().find(known);
        if old.as_ref().is_some_and(|a| a.question() == Some(q)) {
            return false;
        }
        let shown = Question {
            tool_call: None,
            ..q.clone()
        };
        let id = self.record.name_request(&q.id, &shown);
        let asking = match self.record.questions.get(&q.id) {
            Some((known, n)) if *known == id => *n,
            _ => {
                let n = self.record.next_asking();
                self.record.questions.insert(q.id.clone(), (id.clone(), n));
                n
            }
        };
        let new = Ask::of_agent(q.clone(), card(id.clone(), asking, q), form(thread, (&id, asking), q));
        match old {
            Some(old) => *old = new,
            None => self.asks.push(new),
        }
        true
    }

    /// Show a form of the agent, in the place of another one under its id.
    pub fn put_question(&mut self, id: &str, q: &Question, emit: &mut dyn FnMut(Event)) {
        if !self.add_question(id, q) {
            return;
        }
        let thread = &mut self.record.thread;
        (thread.status, thread.snoozed) = (Status::Approval, None);
        thread.rise(moment());
        emit(self.asked(id));
    }

    /// Take away a form that is answered or taken back.
    pub fn drop_question(&mut self, id: &str, question: &str, emit: &mut dyn FnMut(Event)) {
        self.record.questions.remove(question);
        self.asks.retain(|a| a.question().is_none_or(|q| q.id != question));
        if self.record.thread.status == Status::Approval && !self.blocked() {
            self.record.thread.status = self.record.after_answer();
        }
        emit(self.asked(id));
    }
}

impl Hub {
    /// Show exactly the forms that shed says are open.
    pub fn line_up_questions(&self, thread: &str, open: &[Question]) -> Result<(), Error> {
        self.change_asks(thread, |live| {
            let still = |a: &Ask| a.question().is_none_or(|q| open.iter().any(|o| o.id == q.id));
            live.asks.retain(still);
            live.record.questions.retain(|id, _| open.iter().any(|q| q.id == *id));
            for q in open {
                live.add_question(thread, q);
            }
        })
    }

    fn question(&self, thread: &str, ask: &str) -> Result<Option<(Question, u64)>, Error> {
        let mut world = self.world();
        let card = world.live(thread)?.asks.iter().find(|a| a.is(ask));
        Ok(card.and_then(|a| a.question().map(|q| (q.clone(), a.asking()))))
    }

    fn settle_question(
        &self,
        thread: &str,
        q: &Question,
        asking: u64,
        with: Option<Map<String, Value>>,
        may: &dyn Fn(&World) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let action = if with.is_some() {
            AnswerAction::Accept
        } else {
            AnswerAction::Decline
        };
        let name = {
            let mut world = self.world();
            may(&world)?;
            world.live(thread)?.record.terminal.clone()
        };
        self.shed().answer(&AnswerParams {
            name,
            request: Some(q.id.clone()),
            action,
            content: with.unwrap_or_default(),
        })?;
        self.change_asks(thread, |live| {
            if live.record.questions.get(&q.id).is_some_and(|&(_, n)| n == asking) {
                live.record.questions.remove(&q.id);
            }
            live.asks.retain(|a| a.asking() != asking);
        })
    }

    /// Answer a form of the agent with a button of its card; false when the card is another one.
    pub fn answer_question(
        &self,
        thread: &str,
        ask: &str,
        choice: &str,
        may: &dyn Fn(&World) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        let Some((q, asking)) = self.question(thread, ask)? else {
            return Ok(false);
        };
        let picked = match choice.strip_prefix(PICK).zip(single(&q)) {
            Some((at, field)) => {
                let Some(value) = value(field, at)? else {
                    return fail("The agent does not offer that");
                };
                Some(Map::from_iter([(field.id.clone(), value)]))
            }
            None => None,
        };
        self.settle_question(thread, &q, asking, picked, may)?;
        Ok(true)
    }

    /// Send a filled in form to the agent; false when it is not one of the agent's.
    pub fn fill_question(
        &self,
        thread: &str,
        ask: &str,
        args: &[Arg],
        may: &dyn Fn(&World) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        let Some((q, asking)) = self.question(thread, ask)? else {
            return Ok(false);
        };
        self.settle_question(thread, &q, asking, Some(content(&q, args)?), may)?;
        Ok(true)
    }
}
