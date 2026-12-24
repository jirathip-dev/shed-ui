use std::sync::Arc;

use serde_json::Value;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Action, Block, Glyph, Outcome, Page, Project, Reply, Row, Tone, fmt};

use super::{Args, done, empty, halves, joined, line, pick, section, switch, tabs, text as area, unknown, whole};
use crate::hub::{Hub, Seat};
use crate::{Error, fail, now};
use shed_ui_forge::{Forge, Step, many, number, text, time};

const KINDS: [(&str, &str); 4] = [
    ("open", "Open"),
    ("assigned", "Assigned to you"),
    ("mine", "Yours"),
    ("closed", "Closed"),
];

fn labelled(mut row: Row, issue: &Value) -> Row {
    for label in many(issue, "/labels") {
        row = row.tag(text(label, "/name"), Tone::Plain);
    }
    row
}

fn listed(project: &Project, issue: &Value) -> Row {
    let open = text(issue, "/state") == "OPEN";
    let row = Row::new(Glyph::Issue, text(issue, "/title"))
        .about(joined([
            format!("{} #{}", project.name, number(issue, "/number")),
            text(issue, "/author/login"),
        ]))
        .side(fmt::ago(now(), time(issue, "/updatedAt")))
        .tone(if open { Tone::Good } else { Tone::Info })
        .to(format!("issue/{}/{}", project.id, number(issue, "/number")));
    labelled(row, issue)
}

fn actions(project: &str, issue: &Value, site: &str) -> Vec<Action> {
    let act = |name: &str, verb: &str| {
        Action::new(name, format!("issue.{verb}"))
            .arg("project", project)
            .arg("number", number(issue, "/number").to_string())
    };
    let last = if text(issue, "/state") == "OPEN" {
        act("Close", "close").confirm("Close this issue?")
    } else {
        act("Reopen", "reopen")
    };
    vec![
        act("Start a thread", "thread")
            .input(area("text", "What should the agent do?").value("Fix this issue."))
            .input(switch("worktree", "In its own worktree", true)),
        act("Comment", "comment").input(area("text", "Comment")),
        last,
        Action::new(format!("Open on {site}"), "pull.link").arg("link", text(issue, "/url")),
    ]
}

impl Hub {
    pub(super) fn issues_page(&self, kind: &str) -> Page {
        let kind = if kind.is_empty() { "open" } else { kind };
        let mut found: Vec<(u64, Row)> = Vec::new();
        let mut blocks: Vec<Block> = Vec::new();
        for (project, issues) in self.ask_all(|forge| forge.issues(kind)) {
            match issues {
                Ok(issues) => found.extend(issues.iter().map(|i| (time(i, "/updatedAt"), listed(&project, i)))),
                Err(e) => blocks.push(Row::new(Glyph::Alert, &project.name).about(e.0).tone(Tone::Bad).into()),
            }
        }
        found.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        blocks.extend(found.into_iter().map(|(_, row)| row.into()));
        if blocks.is_empty() {
            blocks.push(empty("Nothing here. Issues come from the sites your projects are on."));
        }
        let new = Action::new("New issue", "issue.new")
            .input(pick("project", "Project", None, self.project_choices(), None))
            .input(line("title", "Title"))
            .input(area("text", "Description"));
        Page {
            title: "Issues".into(),
            tabs: tabs("issues", kind, &KINDS),
            actions: vec![new],
            blocks,
            refresh: 60,
            ..Page::default()
        }
    }

    pub(super) fn issue_page(&self, rest: &str) -> Result<Page, Error> {
        let (id, number) = halves(rest);
        let number = whole(number)?;
        let (project, dir) = self.at_project(id)?;
        let forge = self.forge_at(&dir)?;
        let issue = forge.issue(number)?;
        let open = text(&issue, "/state") == "OPEN";
        let (word, tone) = if open {
            ("Open", Tone::Good)
        } else {
            ("Closed", Tone::Info)
        };
        let head = Row::new(Glyph::Issue, text(&issue, "/author/login"))
            .about(format!("opened {}", fmt::since(now(), time(&issue, "/createdAt"))))
            .tone(tone)
            .tag(word, tone);
        let body = text(&issue, "/body");
        let mut blocks = vec![
            labelled(head, &issue).into(),
            if body.trim().is_empty() {
                empty("No description")
            } else {
                Block::Markdown { text: body }
            },
            section("Comments", ""),
        ];
        let said = many(&issue, "/comments");
        for note in said {
            let row = Row::new(Glyph::Chat, text(note, "/author/login"));
            blocks.push(row.side(fmt::ago(now(), time(note, "/createdAt"))).into());
            blocks.push(Block::Markdown {
                text: text(note, "/body"),
            });
        }
        if said.is_empty() {
            blocks.push(empty("Nobody has said anything yet"));
        }
        Ok(Page {
            title: text(&issue, "/title"),
            about: format!("{} #{number}", project.name),
            back: Some("issues/open".into()),
            actions: actions(id, &issue, forge.name()),
            blocks,
            ..Page::default()
        })
    }

    pub(super) fn issue_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let (project, dir) = self.at_project(args.need("project")?)?;
        let forge = self.forge_at(&dir)?;
        if verb == "new" {
            let number = forge.report(args.need("title")?, args.get("text"))?;
            return Ok(super::go(format!("issue/{}/{number}", project.id)));
        }
        let number = args.number("number")?;
        match verb {
            "comment" => forge.tend(number, Step::Comment(args.need("text")?))?,
            "close" => forge.tend(number, Step::Close)?,
            "reopen" => forge.tend(number, Step::Reopen)?,
            "thread" => return self.issue_thread(&project, forge.as_ref(), number, args),
            _ => return unknown(),
        }
        Ok(done("Done"))
    }

    fn issue_thread(
        self: &Arc<Self>,
        project: &Project,
        forge: &dyn Forge,
        number: u64,
        args: &Args,
    ) -> Result<Outcome, Error> {
        let issue = forge.issue(number)?;
        let ask = format!(
            "{}\n\nIssue #{number}: {} ({})\n\n{}",
            args.need("text")?,
            text(&issue, "/title"),
            text(&issue, "/url"),
            text(&issue, "/body")
        );
        let start = StartThread {
            text: ask,
            worktree: args.on("worktree"),
            ..self.starting(project)?
        };
        let Reply::Thread { thread } = self.start_on(start, Seat::New)? else {
            return fail("The thread did not start");
        };
        Ok(Outcome {
            thread: Some(thread.id),
            ..Outcome::default()
        })
    }
}
