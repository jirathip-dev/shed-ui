use std::sync::Arc;

use shed_ui_core::{Action, Block, Glyph, Outcome, Page, Project, Row, Tone, fmt};
use shed_ui_forge::Forge;

use super::patches::open_patch;
use super::{Args, Doors, done, empty, go, line, pick, section, text as area, unknown};
use crate::guide::{Guide, Rules, Run, Stop, mark};
use crate::hub::Hub;
use crate::{Error, now};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("guides", |hub, _| Ok(hub.guides_page()))],
    acts: &[("guide", Hub::guide_act)],
};

fn act(name: &str, verb: &str, at: (&str, u64)) -> Action {
    Action::new(name, format!("guide.{verb}"))
        .arg("project", at.0)
        .arg("number", at.1.to_string())
}

fn place(at: (&str, u64)) -> String {
    format!("pull/{}/{}/guide", at.0, at.1)
}

fn overview(guide: &Guide, at: (&str, u64)) -> Vec<Block> {
    let row = |(n, stop): (usize, &Stop)| {
        let seen = guide.seen.contains(&n);
        let glyph = if seen { Glyph::Check } else { Glyph::Flow };
        let files = match stop.files.len() {
            1 => "1 file".to_owned(),
            n => format!("{n} files"),
        };
        let row = Row::new(glyph, format!("{}. {}", n.saturating_add(1), stop.title))
            .about(&stop.look)
            .side(files)
            .to(format!("{}/{n}", place(at)));
        let row = if stop.look.is_empty() {
            row
        } else {
            row.tag("Look closely", Tone::Info)
        };
        if seen { row.tone(Tone::Good).into() } else { row.into() }
    };
    let by = format!("Written by {} · {}", guide.by, fmt::ago(now(), guide.made));
    let mut out = vec![section("The tour", by)];
    out.extend(guide.stops.iter().enumerate().map(row));
    out
}

fn stop_blocks(stop: &Stop, n: usize, of: usize, at: (&str, u64)) -> Vec<Block> {
    let mut out = vec![section(&stop.title, format!("Stop {} of {of}", n.saturating_add(1)))];
    if !stop.look.is_empty() {
        let look = Row::new(Glyph::Alert, "Look closely").about(&stop.look);
        out.push(look.tone(Tone::Info).into());
    }
    if !stop.text.is_empty() {
        out.push(Block::Markdown {
            text: stop.text.clone(),
        });
    }
    for part in &stop.parts {
        if !part.about.is_empty() {
            out.push(Block::Markdown {
                text: part.about.clone(),
            });
        }
        out.push(Block::Diff(open_patch(part.diff.clone(), at)));
    }
    let shown = |path: &str| {
        stop.parts
            .iter()
            .any(|p| p.diff.starts_with(&format!("diff --git a/{path} b/")))
    };
    let mut files = stop
        .files
        .iter()
        .filter(|f| !f.about.is_empty() || !shown(&f.path))
        .peekable();
    if files.peek().is_some() {
        out.push(section("Files", ""));
        out.extend(files.map(|f| Row::new(Glyph::None, &f.path).about(&f.about).into()));
    }
    if !stop.questions.is_empty() {
        out.push(section("Worth asking", ""));
        out.extend(stop.questions.iter().map(|q| {
            let ask = act("Ask an agent", "ask", at)
                .arg("stop", n.to_string())
                .input(area("text", "Question").value(q));
            Row::new(Glyph::Chat, q).act(ask).into()
        }));
    }
    out
}

fn stop_actions(guide: &Guide, n: usize, at: (&str, u64)) -> Vec<Action> {
    let to = |name: &str, verb: &str| act(name, verb, at).arg("stop", n.to_string());
    let last = n.saturating_add(1) >= guide.stops.len();
    let mut out = vec![to(if last { "Finish" } else { "Next stop" }, "next")];
    if n > 0 {
        out.push(to("Previous stop", "back"));
    }
    out.push(to("Ask an agent", "ask").input(area("text", "Question")));
    out
}

fn standing(run: Option<&Run>) -> Option<Block> {
    let row = match run? {
        Run::Writing(since) => Row::new(Glyph::Clock, "An agent is reading the change")
            .about("This takes a few minutes. You can leave this page")
            .side(fmt::duration(now().saturating_sub(*since)))
            .tone(Tone::Info),
        Run::Failed(why) => Row::new(Glyph::Alert, "The guide was not written")
            .about(why)
            .tone(Tone::Bad),
    };
    Some(row.into())
}

fn wishes(rules: &Rules) -> shed_ui_core::Input {
    area("wishes", "What should a guide look at?")
        .hint("Say how errors reach the user")
        .value(&rules.wishes)
}

impl Hub {
    pub(super) fn guide_page(&self, page: &mut Page, id: &str, number: u64, rest: &str, forge: &dyn Forge) {
        let at = (id, number);
        let (guide, run) = self.guide(id, number);
        let writing = matches!(run, Some(Run::Writing(_)));
        page.refresh = if writing { 3 } else { 0 };
        page.blocks.extend(standing(run.as_ref()));
        let Some(guide) = guide else {
            page.actions = Vec::new();
            if !writing {
                page.actions.push(act("Write guide", "write", at));
                page.blocks.push(empty(
                    "An agent reads this change and puts it in order: where to start, what to look at closely, and what is \
                     only mechanical. It can read, and nothing else.",
                ));
            }
            return;
        };
        let stop = rest.parse::<usize>().ok().and_then(|n| Some((n, guide.stops.get(n)?)));
        if let Some((n, stop)) = stop {
            page.actions = stop_actions(&guide, n, at);
            page.back = Some(place(at));
            page.blocks.extend(stop_blocks(stop, n, guide.stops.len(), at));
            return;
        }
        page.actions = Vec::new();
        if !writing {
            page.actions.push(act("Rewrite guide", "write", at));
        }
        if forge.diff(number).is_ok_and(|now| mark(&now) != guide.of) {
            let row = Row::new(Glyph::Alert, "The pull request changed after this guide was written");
            page.blocks.push(row.tone(Tone::Info).into());
        }
        page.blocks.extend(overview(&guide, at));
    }

    fn guides_page(&self) -> Page {
        let rules = self.guide_rules(None);
        let agents = self.guide_agents();
        let named = |id: &String| agents.iter().find(|(a, _)| a == id).map(|(_, name)| name.clone());
        let by = rules.agent.as_ref().map(|id| named(id).unwrap_or_else(|| id.clone()));
        let set = Action::new("Change", "guide.set")
            .input(pick(
                "agent",
                "Agent",
                Some("The one new threads use, if it can be kept to reading"),
                agents.clone(),
                rules.agent.as_deref(),
            ))
            .input(
                line("model", "Model id")
                    .hint("Empty for the agent's own")
                    .value(rules.model.clone().unwrap_or_default()),
            )
            .input(wishes(&rules));
        let by = by.unwrap_or_else(|| "The agent new threads use".into());
        let about = if rules.wishes.is_empty() {
            "No wishes of your own"
        } else {
            &rules.wishes
        };
        Page {
            title: "Review guides".into(),
            about: "An agent puts a pull request in order for you to read. Choose which one, and what it should mind."
                .into(),
            blocks: vec![Row::of_any(rules.agent.as_deref(), by).about(about).act(set).into()],
            ..Page::default()
        }
    }

    pub(super) fn guide_wishes(&self, project: &str) -> Action {
        Action::new("Review guides", "guide.set")
            .arg("project", project)
            .input(wishes(&self.guide_rules(Some(project))))
    }

    pub(super) fn guide_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        if verb == "set" {
            let rules = Rules {
                agent: args.some("agent"),
                model: args.some("model"),
                wishes: args.get("wishes").to_owned(),
            };
            self.set_guide_rules(args.some("project").as_deref(), &rules)?;
            return Ok(done("Saved. The next guide follows it"));
        }
        let (project, dir) = self.at_project(args.need("project")?)?;
        let number = args.number("number")?;
        let at = (project.id.as_str(), number);
        if verb == "write" {
            self.write_guide(&project, number);
            return Ok(go(place(at)));
        }
        let stop = usize::try_from(args.number("stop")?).unwrap_or_default();
        let to = |n: usize| Ok(go(format!("{}/{n}", place(at))));
        match verb {
            "next" => {
                self.guide_seen(at.0, number, stop)?;
                to(stop.saturating_add(1))
            }
            "back" => to(stop.saturating_sub(1)),
            "ask" => {
                let ask = self.about_stop(&project, number, stop, args.need("text")?);
                self.pull_thread(&project, self.forge_at(&dir)?.as_ref(), number, &ask)
            }
            _ => unknown(),
        }
    }

    fn about_stop(&self, project: &Project, number: u64, stop: usize, ask: &str) -> String {
        let guide = self.guide(&project.id, number).0;
        let Some(stop) = guide.and_then(|g| g.stops.get(stop).cloned()) else {
            return ask.to_owned();
        };
        let files: Vec<&str> = stop.files.iter().map(|f| f.path.as_str()).collect();
        format!("This is about “{}” ({}).\n\n{ask}", stop.title, files.join(", "))
    }
}
