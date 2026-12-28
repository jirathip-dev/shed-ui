use std::collections::BTreeMap;

use serde_json::{Value, json};
use shed_client::Calls as _;
use shed_client::proto::{CheckParams, Ref, Tools, Why};
use shed_ui_core::{Action, Block, Glyph, Input, InputKind, Outcome, Page, Row, Thread, Tone};

use super::{Args, Doors, details, done, empty, line, long, pick, section, sure, text, unknown};
use crate::hub::Hub;
use crate::oauth;
use crate::own::{GROUPS, OWN};
use crate::servers::{KEYS, Kept, Values, checked, given, read, shown, source};
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("tools", |hub, _| Ok(hub.tools_page()))],
    acts: &[("tool", |hub, verb, args| hub.tool_act(verb, args))],
};

const CLAUDE: &str = "~/.claude.json";

fn reason(why: &Why, kept: &Kept) -> String {
    match why {
        Why::NoKey { key } => {
            let own = kept.secret("");
            let name = key.strip_prefix("secret:").unwrap_or(key);
            if oauth::is_key(name) {
                return "Needs you to sign in".into();
            }
            format!("Needs {}", name.strip_prefix(&own).unwrap_or(name))
        }
        Why::NoCommand => "Its command is not installed".into(),
        Why::AgentTakesNone => "The default agent takes none".into(),
        _ => "Cannot start".into(),
    }
}

fn found(have: &[Kept]) -> Vec<(String, Value)> {
    let file = std::fs::read(crate::calls::expand(CLAUDE)).unwrap_or_default();
    let whole: Value = serde_json::from_slice(&file).unwrap_or_default();
    let servers = whole.get("mcpServers").cloned().unwrap_or_default();
    let servers: BTreeMap<String, Value> = serde_json::from_value(servers).unwrap_or_default();
    let new = |(name, _): &(String, Value)| checked(name).is_ok() && !have.iter().any(|k| k.server.name == *name);
    servers.into_iter().filter(new).collect()
}

fn blank(mut server: Value) -> Value {
    for group in ["env", "headers"] {
        if let Some(values) = server.get_mut(group).and_then(Value::as_object_mut) {
            for value in values.values_mut() {
                let name = value.as_str().is_some_and(|v| v.starts_with("${") && v.ends_with('}'));
                if !name {
                    *value = Value::String(String::new());
                }
            }
        }
    }
    server
}

fn fields(action: Action, now: Option<&Kept>) -> Action {
    let tools = now.and_then(|k| k.server.tools.as_ref());
    let at = now.map_or_default(|k| shown(&k.server.source));
    action
        .input(
            line("at", "Command or address")
                .hint("npx -y @playwright/mcp@latest")
                .value(at),
        )
        .input(
            line("tools", "Only these tools")
                .hint("Empty for all; otherwise names with commas")
                .value(tools.map_or_default(|t| t.join(", "))),
        )
}

fn wanted(args: &Args) -> Option<Vec<String>> {
    let names = args.some("tools")?;
    let names = names.split(',').map(str::trim).filter(|n| !n.is_empty());
    Some(names.map(str::to_owned).collect()).filter(|n: &Vec<String>| !n.is_empty())
}

fn alone() -> CheckParams {
    CheckParams {
        no_default_mcp: true,
        ..CheckParams::default()
    }
}

impl Hub {
    /// The servers that agents get.
    pub fn servers(&self) -> Vec<Kept> {
        self.world().db.get("servers").ok().flatten().unwrap_or_default()
    }

    /// The servers an agent can start with, and what is said about those it cannot.
    pub fn tools_for(&self, thread: &Thread) -> (Option<Tools>, Option<String>) {
        let mut tools = given(&self.servers(), thread.project.as_deref());
        tools.servers.extend(self.own_server(&thread.id));
        if tools.servers.is_empty() {
            return (None, None);
        }
        let check = CheckParams {
            agent: thread.agent.clone(),
            tools: tools.clone(),
            ..alone()
        };
        let missing = match self.shed().tools_check(&check) {
            Ok(reply) => reply.missing,
            Err(e) => return (None, Some(format!("The MCP servers were left out. shed: {e}"))),
        };
        tools.servers.retain(|s| !missing.iter().any(|m| m.name == s.name));
        let (own, given) = tools.servers.into_iter().partition(|s| s.name == OWN);
        tools.servers = self.with_views(&thread.id, given);
        tools.servers.extend::<Vec<_>>(own);
        let names = missing.iter().map(|m| m.name.as_str()).filter(|n| *n != OWN);
        let names: Vec<&str> = names.collect();
        let told = format!(
            "Started without {}. Settings, Tools and secrets says why.",
            names.join(", ")
        );
        (
            (!tools.servers.is_empty()).then_some(tools),
            (!names.is_empty()).then_some(told),
        )
    }

    fn why_not(&self, kept: &Kept) -> Option<String> {
        let world = self.world();
        let first = || world.agents.iter().find(|a| a.installed).map(|a| a.id.clone());
        let agent = world.defaults.agent.clone().or_else(first)?;
        drop(world);
        let tools = Tools {
            servers: vec![kept.server.clone()],
            keys: Some(KEYS.to_owned()),
            ..Tools::default()
        };
        let reply = self
            .shed()
            .tools_check(&CheckParams {
                agent,
                tools,
                ..alone()
            })
            .ok()?;
        reply.missing.first().map(|m| reason(&m.why, kept))
    }

    fn server_row(&self, kept: &Kept, projects: &[(String, String)]) -> Block {
        let name = |id: &String| {
            projects
                .iter()
                .find(|(p, _)| p == id)
                .map_or("a removed project", |(_, n)| n)
        };
        let project = kept.project.clone().unwrap_or_default();
        let act = |title: &str, verb: &str| {
            Action::new(title, format!("tool.{verb}"))
                .arg("name", &kept.server.name)
                .arg("project", &project)
        };
        let mut row = Row::new(Glyph::Terminal, &kept.server.name);
        if let Some(project) = &kept.project {
            row = row.tag(format!("Only in {}", name(project)), Tone::Plain);
        }
        for project in &kept.without {
            row = row.tag(format!("Not in {}", name(project)), Tone::Plain);
        }
        row = if kept.on {
            match self.why_not(kept) {
                Some(why) => row.tag(why, Tone::Warn).tone(Tone::Warn),
                None => row.tone(Tone::Good),
            }
        } else {
            row.tag("Off", Tone::Plain)
        };
        let (signs, needs) = (
            oauth::applies(&kept.server.source),
            kept.server.source.refs().values().any(oauth::signs),
        );
        if signs && needs {
            row = self.sign_row(row, kept);
        }
        let keys = kept.server.source.refs().keys();
        row = row
            .act(act(if kept.on { "Turn off" } else { "Turn on" }, "flip"))
            .act(fields(act("Change", "change"), Some(kept)))
            .act(
                act("Set a value", "set")
                    .input(line("key", "Variable or header").value(keys.map(String::as_str).next().unwrap_or("")))
                    .input(Input::new("value", "Value", InputKind::Secret).hint("Or ${NAME} for one shed has")),
            );
        if signs && !needs {
            row = self.sign_row(row, kept);
        }
        if kept.project.is_none() && !projects.is_empty() {
            let choice = pick("where", "Project", None, projects.to_vec(), None);
            row = row.act(act("On or off in a project", "without").input(choice));
        }
        let question = "Remove this server and its saved values?";
        let remove = sure("Remove", "tool.remove", question)
            .arg("name", &kept.server.name)
            .arg("project", &project);
        row.act(remove).into()
    }

    fn sign_row(&self, row: Row, kept: &Kept) -> Row {
        let act = |verb: &str| oauth::action(verb, &kept.server.name, kept.project.as_deref());
        if self.expects(kept) {
            let at = line("address", "Address").hint("Where the browser ended, if that page did not open");
            return row
                .tag("Waiting for your browser", Tone::Info)
                .act(act("enter"))
                .act(act("finish").input(at));
        }
        if self.signed(kept) {
            return row.tag("Signed in", Tone::Good).act(act("leave"));
        }
        row.act(act("enter"))
    }

    pub(super) fn tools_page(&self) -> Page {
        let (all, projects) = (self.servers(), self.project_choices());
        let place = || pick("project", "Where", Some("Every project"), projects.clone(), None);
        let mut blocks: Vec<Block> = all.iter().map(|k| self.server_row(k, &projects)).collect();
        if blocks.is_empty() {
            blocks.push(empty(
                "No servers yet. Agents still load the ones in their own settings",
            ));
        }
        blocks.push(section("Built in", "What this app lets every agent do"));
        let off = self.withheld();
        blocks.extend(GROUPS.iter().map(|group| {
            let row = Row::new(Glyph::Gear, group.name).about(group.about);
            let (row, flip) = if off.iter().any(|o| o == group.id) {
                (row.tag("Off", Tone::Plain), "Turn on")
            } else {
                (row.tone(Tone::Good), "Turn off")
            };
            row.act(Action::new(flip, "tool.own").arg("group", group.id)).into()
        }));
        let found = found(&all);
        if !found.is_empty() {
            blocks.push(section(
                "Found in Claude",
                "Only Claude has these. Add one and every agent gets it. Keys do not come along",
            ));
            blocks.extend(found.iter().map(|(name, _)| {
                Row::new(Glyph::Terminal, name)
                    .act(Action::new("Add", "tool.adopt").arg("name", name))
                    .into()
            }));
        }
        let mut more: Vec<Block> = Vec::new();
        more.extend(all.iter().map(|k| long(&k.server.name, shown(&k.server.source))));
        more.push(long("Where values are", "In this computer's keychain"));
        blocks.extend(details(more));
        let add = Action::new("Add a server", "tool.add").input(line("name", "Name").hint("playwright"));
        Page {
            title: "MCP servers".into(),
            about: "Tools that every agent can use, from its next start on.".into(),
            actions: vec![
                fields(add, None).input(place()),
                Action::new("Paste from its docs", "tool.paste")
                    .input(text("json", "JSON").hint(r#"{"mcpServers": {"name": {"command": "…"}}}"#))
                    .input(place()),
            ],
            blocks,
            refresh: if all.iter().any(|k| self.expects(k)) { 2 } else { 0 },
            ..Page::default()
        }
    }

    fn take_in(&self, new: Vec<(Kept, Values)>) -> Result<Outcome, Error> {
        let mut all = self.servers();
        for (kept, values) in new {
            if all.iter().any(|k| k.is(&kept.server.name, kept.project.as_deref())) {
                return fail(format!("There is already a server called {}", kept.server.name));
            }
            for (name, value) in values {
                self.give_shed(Some(KEYS), &name, value)?;
            }
            all.push(kept);
        }
        self.world().db.set("servers", &all)?;
        Ok(done("Added. Agents have it from their next start on"))
    }

    pub(super) fn tool_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let project = args.some("project");
        match verb {
            "paste" => self.take_in(read(args.need("json")?, project.as_deref())?),
            "add" => {
                let name = checked(args.need("name")?)?;
                let mut kept = read(&json!({name: {"command": "-"}}).to_string(), project.as_deref())?;
                for (kept, _) in &mut kept {
                    (kept.server.source, kept.server.tools) = (source(args.get("at"))?, wanted(args));
                }
                self.take_in(kept)
            }
            "own" => {
                let (mut off, group) = (self.withheld(), args.need("group")?);
                if !GROUPS.iter().any(|g| g.id == group) {
                    return fail("There are no such tools");
                }
                let count = off.len();
                off.retain(|o| o != group);
                if off.len() == count {
                    off.push(group.to_owned());
                }
                self.world().db.set("own-off", &off)?;
                Ok(done("Saved. Agents follow at their next start"))
            }
            "adopt" => {
                let name = args.need("name")?;
                let Some((name, server)) = found(&self.servers()).into_iter().find(|(n, _)| n == name) else {
                    return fail("Claude does not have that server any more");
                };
                self.take_in(read(&json!({name: blank(server)}).to_string(), None)?)
            }
            _ => self.server_act(verb, args),
        }
    }

    fn server_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let project = args.some("project");
        let mut all = self.servers();
        let name = args.need("name")?;
        let Some(kept) = all.iter_mut().find(|k| k.is(name, project.as_deref())) else {
            return fail("That server is gone");
        };
        match verb {
            "enter" => {
                let client = args.some("client");
                let secret = args.get("secret");
                return self.enter(kept, client.as_deref().map(|id| (id, secret)));
            }
            "finish" => {
                let name = self.arrive(args.need("address")?)?;
                return Ok(done(format!("Signed in to {name}")));
            }
            "leave" => {
                self.leave_all(kept)?;
                return Ok(done("Signed out"));
            }
            "flip" => kept.on = !kept.on,
            "change" => {
                if shown(&kept.server.source) != args.get("at") {
                    self.leave_all(kept)?;
                    kept.server.source.refs_mut().retain(|_, v| !oauth::signs(v));
                }
                let refs = kept.server.source.refs().clone();
                (kept.server.source, kept.server.tools) = (source(args.need("at")?)?, wanted(args));
                *kept.server.source.refs_mut() = refs;
            }
            "set" => {
                if args.get("key").eq_ignore_ascii_case(oauth::HEADER) {
                    self.leave_all(kept)?;
                    kept.server.source.refs_mut().retain(|_, v| !oauth::signs(v));
                }
                if let Some((name, value)) = kept.put(args.need("key")?, args.need("value")?)? {
                    self.give_shed(Some(KEYS), &name, value)?;
                }
            }
            "without" => {
                let place = args.need("where")?.to_owned();
                let count = kept.without.len();
                kept.without.retain(|p| *p != place);
                if kept.without.len() == count {
                    kept.without.push(place);
                }
            }
            "remove" => {
                self.leave_all(kept)?;
                for value in kept.server.source.refs().values().filter(|v| !oauth::signs(v)) {
                    if let Ref::Secret(name) = value {
                        self.shed().secret_rm(Some(KEYS), name)?;
                    }
                }
                all.retain(|k| !k.is(name, project.as_deref()));
            }
            _ => return unknown(),
        }
        self.world().db.set("servers", &all)?;
        Ok(done("Saved. Agents follow at their next start"))
    }
}
