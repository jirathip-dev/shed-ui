use std::sync::Arc;

use serde_json::Value;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Action, Block, Glyph, Outcome, Page, Project, Reply, Row, Tone, fmt};

use super::views::List;
use super::{Args, Doors, done, edits, empty, halves, joined, line, pick, section, switch, text as area, unknown};
use crate::hub::{Hub, Seat};
use crate::trackers::Issue;
use crate::{Error, fail, now};
use shed_ui_forge::{many, number, text, time, yes};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("issues", |hub, rest| Ok(hub.issues_page(rest))),
        ("issue", |hub, rest| hub.issue_page(rest)),
    ],
    acts: &[("issue", Hub::issue_act)],
};

const KINDS: [(&str, &str); 4] = [
    ("open", "Open"),
    ("assigned", "Assigned to you"),
    ("mine", "Yours"),
    ("closed", "Closed"),
];

const LIST: List = List {
    id: "issues",
    title: "Issues",
    kinds: &KINDS,
    ask: |hub, kind| {
        let mut all = hub.ask_all(|forge| forge.issues(kind));
        all.extend(hub.ask_trackers(kind));
        all
    },
    row: listed,
    drafts: false,
};

fn labelled(mut row: Row, issue: &Value) -> Row {
    for label in many(issue, "/labels") {
        row = row.tag(text(label, "/name"), Tone::Plain);
    }
    row
}

fn called(issue: &Value) -> String {
    match text(issue, "/key") {
        key if key.is_empty() => format!("#{}", number(issue, "/number")),
        key => key,
    }
}

fn listed(project: &Project, issue: &Value) -> Row {
    let open = text(issue, "/state") == "OPEN";
    let row = Row::new(Glyph::Issue, text(issue, "/title"))
        .about(joined([
            format!("{} {}", project.name, called(issue)),
            text(issue, "/author/login"),
        ]))
        .side(fmt::ago(now(), time(issue, "/updatedAt")))
        .tone(if open { Tone::Good } else { Tone::Info })
        .to(format!(
            "issue/{}/{}",
            project.id,
            called(issue).trim_start_matches('#')
        ));
    labelled(row, issue)
}

fn actions(project: &str, issue: &Value, site: &str) -> Vec<Action> {
    let act = |name: &str, verb: &str| {
        Action::new(name, format!("issue.{verb}"))
            .arg("project", project)
            .arg("number", called(issue).trim_start_matches('#'))
    };
    let moves = many(issue, "/moves").iter();
    let moves: Vec<(String, String)> = moves.map(|m| (text(m, "/id"), text(m, "/name"))).collect();
    let last = if !moves.is_empty() {
        act("Move", "move").input(pick("state", "To", None, moves, None))
    } else if text(issue, "/state") == "OPEN" {
        act("Close", "close").confirm("Close this issue?")
    } else {
        act("Reopen", "reopen")
    };
    let comment = act("Comment", "comment").input(area("text", "Comment"));
    let comment = if yes(issue, "/desk") {
        comment.input(switch("open", "The customer sees it", false))
    } else {
        comment
    };
    let start = act("Start a thread", "thread")
        .input(area("text", "What should the agent do?").value("Fix this issue."))
        .input(switch("worktree", "In its own worktree", true));
    let edit = edits::action(act("Edit", "edit"), issue);
    let mut out = vec![start, comment, edit, last];
    if yes(issue, "/readOnly") {
        out.truncate(1);
    }
    out.push(Action::new(format!("Open on {site}"), "pull.link").arg("link", text(issue, "/url")));
    out
}

impl Hub {
    fn issue_places(&self) -> Vec<(String, String)> {
        let projects = self.project_choices();
        let followed = self.bound().into_iter().filter_map(|b| {
            let (id, name) = projects.iter().find(|(id, _)| *id == b.project)?;
            Some((format!("{id}//{}", b.group), format!("{name} in {}", b.group)))
        });
        let followed: Vec<_> = followed.collect();
        self.place_choices().into_iter().chain(followed).collect()
    }

    pub(super) fn issues_page(&self, rest: &str) -> Page {
        let new = Action::new("New issue", "issue.new")
            .input(pick("project", "Project", None, self.issue_places(), None))
            .input(line("title", "Title"))
            .input(area("text", "Description"));
        let mut page = self.list_page(&LIST, rest);
        page.actions.push(new);
        page
    }

    pub(super) fn issue_page(&self, rest: &str) -> Result<Page, Error> {
        let (id, key) = halves(rest);
        let project = self.project_at(id)?;
        let at = self.issue_of(id, key)?;
        let issue = at.read()?;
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
        let link = text(&issue, "/url");
        let mut blocks: Vec<Block> = vec![labelled(head, &issue).into()];
        blocks.extend(self.linked_rows(&link));
        blocks.extend([
            if body.trim().is_empty() {
                empty("No description")
            } else {
                Block::Markdown { text: body }
            },
            section("Comments", ""),
        ]);
        let mut actions = actions(id, &issue, at.site());
        actions.extend(self.link_action(&link));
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
            about: format!("{} {}", project.name, at.called()),
            back: Some("issues/open".into()),
            actions,
            blocks,
            ..Page::default()
        })
    }

    pub(super) fn issue_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let (id, group) = args
            .need("project")?
            .split_once("//")
            .unwrap_or((args.get("project"), ""));
        if verb == "new" {
            let key = self.new_issue(id, group, args.need("title")?, args.get("text"))?;
            return Ok(super::go(format!("issue/{id}/{key}")));
        }
        let issue = self.issue_of(id, args.need("number")?)?;
        match verb {
            "comment" => issue.say(args.need("text")?, args.on("open"))?,
            "edit" => {
                let (title, body) = edits::words(args, &issue.read()?)?;
                issue.edit(edits::said(&title, body.as_ref()))?;
            }
            "close" | "reopen" => issue.go(verb)?,
            "move" => issue.go(args.need("state")?)?,
            "thread" => return self.issue_thread(&self.project_at(id)?, &issue, args),
            _ => return unknown(),
        }
        Ok(done("Done"))
    }

    fn issue_thread(self: &Arc<Self>, project: &Project, at: &Issue, args: &Args) -> Result<Outcome, Error> {
        let issue = at.read()?;
        let ask = format!(
            "{}\n\nIssue {}: {} ({})\n\n{}",
            args.need("text")?,
            at.called(),
            text(&issue, "/title"),
            text(&issue, "/url"),
            text(&issue, "/body")
        );
        let start = StartThread {
            text: ask,
            worktree: args.on("worktree"),
            ..self.starting(Some(project))?
        };
        let Reply::Thread { thread } = self.start_on(start, Seat::New)? else {
            return fail("The thread did not start");
        };
        self.tie(&thread.id, &text(&issue, "/url")).ok();
        Ok(Outcome {
            thread: Some(thread.id),
            ..Outcome::default()
        })
    }
}
