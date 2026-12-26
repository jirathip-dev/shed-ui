use std::sync::Arc;

use serde_json::{Map, Value};
use shed_ui_core::call::StartThread;
use shed_ui_core::{Action, Block, Glyph, Input, Outcome, Page, Reply, Row, Tone, fmt};

use super::{Args, Doors, done, go, joined, line, pick, section, sure, switch, text, unknown};
use crate::flows::{Brief, Flow, Kind, Mark, Script, State, choices, sound};
use crate::hub::Hub;
use crate::own::text as word;
use crate::{Error, fail, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("flow", |hub, rest| hub.flow_page(rest)),
        ("flowrun", |hub, rest| hub.flow_run_page(rest)),
    ],
    acts: &[("flow", Hub::flow_act)],
};

const FIRST: &str = "export default {\n  about: \"Says hello\",\n  async run(w, given) {\n    \
    const answer = await w.ask(\"ready\", { title: \"Shall I?\", choices: [\"Yes\", \"No\"] });\n    \
    if (answer?.choice !== \"Yes\") w.stop(\"not now\");\n    \
    await w.step(\"hello\", async () => console.log(\"Hello\"));\n  },\n};\n";
const PREFIX: &str = "in:";

const fn state(state: State, asks: usize) -> (&'static str, Tone) {
    match state {
        State::Running if asks > 0 => ("Waiting for you", Tone::Warn),
        State::Queued => ("Queued", Tone::Plain),
        State::Running => ("Running", Tone::Info),
        State::Paused => ("Paused", Tone::Bad),
        State::Done => ("Done", Tone::Good),
        State::Stopped => ("Stopped early", Tone::Plain),
        State::Cancelled => ("Cancelled", Tone::Plain),
    }
}

fn listed(run: &Brief) -> Row {
    let (word, tone) = state(run.state, run.asks);
    let name = if run.title == run.name { "" } else { &run.name };
    let why = run.why.lines().next().unwrap_or_default();
    let mut row = Row::new(Glyph::Flow, &run.title)
        .about(joined([name.to_owned(), why.to_owned()]))
        .side(fmt::ago(now(), run.started))
        .tone(tone)
        .tag(word, tone)
        .to(format!("flowrun/{}", run.id));
    for tag in &run.tags {
        row = row.tag(tag, Tone::Plain);
    }
    row
}

fn when(script: &Script) -> String {
    let hours = |s: u64| {
        if s.is_multiple_of(3_600) {
            format!("every {} h", s / 3_600)
        } else {
            format!("every {} min", s / 60)
        }
    };
    let on = |yes: bool, what: &str| if yes { what.to_owned() } else { String::new() };
    joined([
        script.about.clone().unwrap_or_default(),
        script.every.map_or_default(hours),
        script.daily.as_ref().map_or_default(|t| format!("daily at {t}")),
        on(script.hook == Some(true), "web hook"),
        on(script.issues.is_some(), "new issues"),
        on(script.pulls.is_some(), "new pull requests"),
        script.limit.map_or_default(|l| format!("at most {l} at once")),
    ])
}

fn field(key: &str, schema: &Value, needed: bool) -> Input {
    let label = if needed {
        key.to_owned()
    } else {
        format!("{key} (optional)")
    };
    let named = format!("{PREFIX}{key}");
    let start = schema
        .get("default")
        .map_or_default(|d| d.as_str().map_or_else(|| d.to_string(), str::to_owned));
    if let Some(all) = schema.get("enum").and_then(Value::as_array) {
        let all = all
            .iter()
            .filter_map(Value::as_str)
            .map(|v| (v.to_owned(), v.to_owned()));
        return Input::choice(named, label, all).value(start);
    }
    match word(schema, "type") {
        "boolean" => switch(&named, &label, start == "true"),
        "object" | "array" => text(&named, &label).hint("As JSON").value(start),
        _ => line(&named, &label).hint(word(schema, "description")).value(start),
    }
}

fn run_form(script: &Script) -> Action {
    let start = Action::new("Run", "flow.run")
        .arg("name", &script.name)
        .tone(Tone::Good);
    let Some(takes) = &script.takes else {
        return start;
    };
    let needs = takes.get("required").and_then(Value::as_array);
    let known = takes.get("properties").and_then(Value::as_object).into_iter().flatten();
    known.fold(start, |form, (key, schema)| {
        let needed = needs.is_some_and(|n| n.iter().any(|k| k == key));
        form.input(field(key, schema, needed))
    })
}

fn given(script: &Script, args: &Args) -> Value {
    let Some(takes) = &script.takes else {
        return Value::Null;
    };
    let mut out = Map::new();
    for (key, schema) in takes.get("properties").and_then(Value::as_object).into_iter().flatten() {
        let said = args.get(&format!("{PREFIX}{key}"));
        let value = match word(schema, "type") {
            "boolean" => Value::Bool(said == "true"),
            _ if said.is_empty() => continue,
            "string" => Value::from(said),
            _ => serde_json::from_str(said).unwrap_or_else(|_| Value::from(said)),
        };
        out.insert(key.clone(), value);
    }
    Value::Object(out)
}

fn question(run: &Flow, mark: &Mark) -> Vec<Block> {
    let act = |name: &str, verb: &str| Action::new(name, verb).arg("id", &run.id).arg("step", &mark.name);
    let title = Some(mark.wish("title")).filter(|t| !t.is_empty()).unwrap_or(&mark.name);
    let offered = choices(mark);
    let mut row = Row::new(Glyph::Person, title).tone(Tone::Warn);
    for choice in &offered {
        let mut one = act(&choice.value, "flow.answer").arg("choice", &choice.value);
        if choice.reason {
            one = one.input(text("reason", "Why"));
        }
        row = row.act(one);
    }
    if offered.is_empty() {
        row = row.act(
            act("Answer…", "flow.answer")
                .tone(Tone::Good)
                .input(text("choice", title)),
        );
    }
    let mut out = vec![row.act(act("No answer", "flow.withdraw")).into()];
    let mut more: Vec<String> = Some(mark.wish("detail").to_owned())
        .filter(|d| !d.is_empty())
        .into_iter()
        .collect();
    more.extend(
        offered
            .iter()
            .filter(|c| !c.about.is_empty())
            .map(|c| format!("- **{}**: {}", c.value, c.about)),
    );
    let links = mark.wants.get("links").and_then(Value::as_array).into_iter().flatten();
    more.extend(links.map(|l| format!("[{}]({})", word(l, "label"), word(l, "url"))));
    if !more.is_empty() {
        out.push(Block::Markdown {
            text: more.join("\n\n"),
        });
    }
    out
}

fn step_row(mark: &Mark) -> Row {
    let (glyph, what) = match mark.kind {
        Kind::Step => (Glyph::Gear, "Code"),
        Kind::Agent => (Glyph::Agent, "An agent"),
        Kind::Ask => (Glyph::Person, "Asks you"),
        Kind::Wait => (Glyph::Clock, "Waits for a signal"),
        Kind::Sleep => (Glyph::Clock, "Waits a while"),
        Kind::Invoke => (Glyph::Flow, "Another workflow"),
        Kind::Pull => (Glyph::Pull, "Waits for a pull request"),
        Kind::Pool => (Glyph::Key, "Waits for its turn"),
    };
    let due = mark.due.map_or_default(|at| match mark.kind {
        Kind::Step => format!("next try in {}", fmt::duration(at.saturating_sub(now()))),
        _ => format!("{} left", fmt::duration(at.saturating_sub(now()))),
    });
    let error = mark.error.as_deref().and_then(|e| e.lines().next()).unwrap_or_default();
    let choice = word(&mark.value, "choice").to_owned();
    let mut row = Row::new(glyph, mark.name.trim_start_matches('@'))
        .about(joined([what.to_owned(), choice, due, error.to_owned()]))
        .side(fmt::ago(now(), mark.at));
    row.thread = mark.works.clone().filter(|_| mark.kind == Kind::Agent);
    if let Some(run) = mark.works.as_ref().filter(|_| mark.kind == Kind::Invoke) {
        row = row.to(format!("flowrun/{run}"));
    }
    match (mark.done, &mark.error) {
        (_, Some(_)) => row.tone(Tone::Bad).tag("Failed", Tone::Bad),
        (true, None) => row.tone(Tone::Good).tag("Done", Tone::Good),
        (false, None) => row.tone(Tone::Info),
    }
}

fn code_form(name: &str, script: Option<&Script>) -> Action {
    let code = script.and_then(|s| std::fs::read_to_string(&s.file).ok());
    let form = Action::new(name, "flow.save");
    let form = match script {
        Some(script) => form.arg("name", &script.name),
        None => form.input(line("name", "Name").hint("Letters, digits, - and _")),
    };
    form.input(text("code", "Code").value(code.as_deref().unwrap_or(FIRST)))
}

impl Hub {
    pub(super) fn flow_blocks(&self) -> Vec<Block> {
        let on = self.flows_on();
        let folder = self.flow_folder().display().to_string();
        let mut out = Vec::new();
        let runs = self.flows();
        let asking: Vec<&Brief> = runs.iter().filter(|r| r.asks > 0).collect();
        if !asking.is_empty() {
            out.push(section("Needs you", ""));
            out.extend(asking.iter().map(|r| listed(r).into()));
        }
        out.push(section(
            "Files",
            "Workflows written as code, with steps that are never done twice",
        ));
        let row = Row::new(Glyph::Folder, folder);
        out.push(if on {
            row.about("Files here run on this computer with your rights")
                .act(code_form("New file…", None))
                .act(
                    Action::new("Have an agent write one…", "flow.write")
                        .input(text("what", "What should it do?"))
                        .input(pick(
                            "agent",
                            "Agent",
                            Some("The usual one"),
                            self.agent_choices(),
                            None,
                        )),
                )
                .act(sure(
                    "Turn off",
                    "flow.off",
                    "Stop running workflow files? Runs go on when you turn it on again.",
                ))
                .into()
        } else {
            row.about("Off. Files in this folder can do anything you can, by themselves and at any time")
                .act(sure("Turn on", "flow.on", "Let the workflow files in this folder run?"))
                .into()
        });
        for script in self.scripts() {
            let row = Row::new(Glyph::Flow, &script.name).to(format!("flow/{}", script.name));
            out.push(match &script.error {
                Some(why) => row.about(why.lines().next().unwrap_or_default()).tone(Tone::Bad).into(),
                None => row.about(when(&script)).act(run_form(&script)).into(),
            });
        }
        let rest: Vec<&Brief> = runs.iter().filter(|r| r.asks == 0).take(40).collect();
        if !rest.is_empty() {
            out.push(section("Runs of files", ""));
            out.extend(rest.iter().map(|r| listed(r).into()));
        }
        out
    }

    pub(super) fn flow_page(&self, name: &str) -> Result<Page, Error> {
        let Some(script) = self.scripts().into_iter().find(|s| s.name == name) else {
            return fail("That workflow file is gone");
        };
        let mut blocks = Vec::new();
        if let Some(why) = &script.error {
            blocks.push(Row::new(Glyph::Alert, "It cannot be read").tone(Tone::Bad).into());
            blocks.push(Block::Code { text: why.clone() });
        }
        if script.hook == Some(true) {
            let key = self.flow_key(name)?;
            blocks.push(section("Web hook", "Anybody who knows this address can start it"));
            blocks.push(Block::Code {
                text: format!("http://127.0.0.1:{}/hook/{}", self.config.port.unwrap_or(7795), key),
            });
            blocks.extend(self.held_blocks(&key));
        }
        blocks.push(section("Code", ""));
        blocks.push(Block::Code {
            text: std::fs::read_to_string(&script.file)?,
        });
        let runs: Vec<Block> = self
            .flows()
            .iter()
            .filter(|r| r.name == name)
            .take(40)
            .map(|r| listed(r).into())
            .collect();
        if !runs.is_empty() {
            blocks.push(section("Runs", ""));
            blocks.extend(runs);
        }
        let mut actions = Vec::new();
        if script.error.is_none() {
            actions.push(run_form(&script));
        }
        actions.push(code_form("Edit", Some(&script)));
        if script.hook == Some(true) {
            actions.push(sure("New address", "flow.rotate", "The old address stops working. Go on?").arg("name", name));
        }
        actions.push(
            sure(
                "Delete",
                "flow.delete",
                "Delete this file? Runs that go on keep their copy.",
            )
            .arg("name", name),
        );
        Ok(Page {
            title: name.to_owned(),
            about: when(&script),
            back: Some("workflows".into()),
            actions,
            blocks,
            refresh: 5,
            ..Page::default()
        })
    }

    pub(super) fn flow_run_page(&self, id: &str) -> Result<Page, Error> {
        let run = self.flow(id)?;
        let (word, tone) = state(run.state, run.asks().count());
        let mut head = Row::new(Glyph::Flow, &run.name)
            .about(fmt::ago(now(), run.started))
            .tone(tone)
            .tag(word, tone);
        for tag in &run.tags {
            head = head.tag(tag, Tone::Plain);
        }
        let mut blocks: Vec<Block> = vec![head.into()];
        if let Some(subject) = &run.subject {
            blocks.push(Block::Markdown {
                text: format!("About {subject}"),
            });
        }
        if !run.why.is_empty() {
            blocks.push(Block::Code { text: run.why.clone() });
        }
        blocks.extend(run.asks().flat_map(|m| question(&run, m)));
        blocks.push(section("Steps", ""));
        blocks.extend(run.marks.iter().map(|m| step_row(m).into()));
        for (name, value) in [("Started with", &run.given), ("Result", &run.result)] {
            if !value.is_null() {
                blocks.push(section(name, ""));
                blocks.push(Block::Code {
                    text: format!("{value:#}"),
                });
            }
        }
        if !run.log.is_empty() {
            blocks.push(section("What it wrote", ""));
            blocks.push(Block::Code {
                text: run.log.join("\n"),
            });
        }
        let mut actions = Vec::new();
        if run.state == State::Paused {
            actions.push(Action::new("Resume", "flow.resume").arg("id", id).tone(Tone::Good));
        }
        if run.state.live() {
            let ask = "End this run and its agents? It cannot go on after that.";
            actions.push(sure("Cancel", "flow.cancel", ask).arg("id", id));
        } else if self.script(&run.name).is_ok() {
            actions.push(Action::new("Run again", "flow.again").arg("id", id));
        }
        Ok(Page {
            title: run.title.clone(),
            back: Some(
                run.parent
                    .map_or_else(|| "workflows".into(), |p| format!("flowrun/{p}")),
            ),
            actions,
            blocks,
            refresh: if run.state.live() { 2 } else { 0 },
            ..Page::default()
        })
    }

    fn save_code(&self, name: &str, code: &str) -> Result<(), Error> {
        if !self.flows_on() {
            return fail("Turn workflow files on first");
        }
        if !sound(name) {
            return fail("A name has only letters, digits, - and _");
        }
        let known = self.scripts().into_iter().find(|s| s.name == name);
        let file = known.map_or_else(|| self.flow_folder().join(format!("{name}.ts")), |s| s.file);
        Ok(std::fs::write(file, code)?)
    }

    fn have_written(self: &Arc<Self>, what: &str, agent: Option<String>) -> Result<Outcome, Error> {
        let mut start: StartThread = self.starting(None)?;
        if let Some(agent) = agent.filter(|a| *a != start.agent) {
            (start.agent, start.model, start.effort) = (agent, None, None);
        }
        start.text = format!(
            "Write a workflow file for shed-ui in {}. First call the tool workflow_guide of shed-ui: it says how such \
             a file looks. When it is written, call the tool workflows to see whether it can be read. Do not start it.\n\n\
             What it should do:\n{what}",
            self.flow_folder().display()
        );
        match self.start_on(start, crate::hub::Seat::New)? {
            Reply::Thread { thread } => Ok(Outcome {
                thread: Some(thread.id),
                ..Outcome::default()
            }),
            _ => fail("The thread did not start"),
        }
    }

    fn delete_code(&self, name: &str) -> Result<Outcome, Error> {
        if let Some(script) = self.scripts().into_iter().find(|s| s.name == name) {
            std::fs::remove_file(script.file)?;
        }
        self.drop_flow_key(name)?;
        Ok(go("workflows"))
    }

    pub(super) fn flow_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "on" | "off" => {
                std::fs::create_dir_all(self.flow_folder())?;
                self.world().db.set("flows-on", &(verb == "on"))?;
                Ok(done(if verb == "on" {
                    "Workflow files run now"
                } else {
                    "Workflow files are off"
                }))
            }
            "write" => self.have_written(args.need("what")?, args.some("agent")),
            "save" => {
                let name = args.need("name")?;
                self.save_code(name, args.need("code")?)?;
                Ok(go(format!("flow/{name}")))
            }
            "delete" => self.delete_code(args.need("name")?),
            "rotate" => {
                self.drop_flow_key(args.need("name")?)?;
                Ok(done("Done"))
            }
            "run" => {
                let script = self.script(args.need("name")?)?;
                let id = self.start_flow(&script.name, given(&script, args), None, None)?;
                Ok(go(format!("flowrun/{id}")))
            }
            _ => self.flow_run_act(verb, args),
        }
    }

    fn flow_run_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        match verb {
            "again" => {
                let old = self.flow(args.need("id")?)?;
                let id = self.start_flow(&old.name, old.given, None, None)?;
                return Ok(go(format!("flowrun/{id}")));
            }
            "answer" => {
                let answer = (args.need("choice")?, args.get("reason"));
                self.answer_flow(args.need("id")?, args.need("step")?, Some(answer))?;
            }
            "withdraw" => self.answer_flow(args.need("id")?, args.need("step")?, None)?,
            "resume" => self.resume_flow(args.need("id")?)?,
            "cancel" => self.cancel_flow(args.need("id")?, "")?,
            _ => return unknown(),
        }
        Ok(done("Done"))
    }
}
