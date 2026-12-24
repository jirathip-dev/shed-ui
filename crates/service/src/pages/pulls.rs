use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Action, Block, Glyph, Input, Outcome, Page, Project, Reply, Row, Tone, fmt};

use super::{Args, done, empty, halves, joined, section, tabs, text as area, unknown};
use crate::hub::{Hub, Seat};
use crate::{Error, fail, now};
use shed_ui_forge::{Forge, Merge, Move, Ways, many, number, text, time, yes};

const KINDS: [(&str, &str); 5] = [
    ("open", "Open"),
    ("review", "Needs your review"),
    ("mine", "Yours"),
    ("merged", "Merged"),
    ("closed", "Closed"),
];

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
struct Checks {
    good: usize,
    waiting: usize,
    bad: usize,
}

fn verdict(check: &Value) -> Tone {
    let done = [text(check, "/conclusion"), text(check, "/state")].concat();
    match done.as_str() {
        "SUCCESS" | "NEUTRAL" | "SKIPPED" => Tone::Good,
        "" | "PENDING" | "EXPECTED" => Tone::Warn,
        _ => Tone::Bad,
    }
}

fn checks(pull: &Value) -> Checks {
    let mut out = Checks::default();
    for check in many(pull, "/statusCheckRollup") {
        match verdict(check) {
            Tone::Good => out.good += 1,
            Tone::Warn => out.waiting += 1,
            _ => out.bad += 1,
        }
    }
    out
}

fn state(pull: &Value) -> (&'static str, Tone) {
    match text(pull, "/state").as_str() {
        "MERGED" => ("Merged", Tone::Info),
        "CLOSED" => ("Closed", Tone::Bad),
        _ if yes(pull, "/isDraft") => ("Draft", Tone::Plain),
        _ => ("Open", Tone::Good),
    }
}

fn dress(mut row: Row, pull: &Value) -> Row {
    let (name, tone) = state(pull);
    row = row.tag(name, tone);
    row = match text(pull, "/reviewDecision").as_str() {
        "APPROVED" => row.tag("Approved", Tone::Good),
        "CHANGES_REQUESTED" => row.tag("Changes requested", Tone::Bad),
        _ => row,
    };
    let seen = checks(pull);
    match seen {
        Checks { bad: 1.., .. } => row.tag(format!("{} failing", seen.bad), Tone::Bad),
        Checks { waiting: 1.., .. } => row.tag(format!("{} running", seen.waiting), Tone::Warn),
        Checks { good: 1.., .. } => row.tag("Checks pass", Tone::Good),
        Checks { .. } => row,
    }
}

fn size(pull: &Value) -> String {
    match ["/additions", "/deletions"].map(|at| pull.pointer(at).and_then(Value::as_u64)) {
        [Some(more), Some(less)] => format!("+{more} −{less}"),
        _ => String::new(),
    }
}

fn listed(project: &Project, pull: &Value) -> Row {
    let row = Row::new(Glyph::Pull, text(pull, "/title"))
        .about(joined([
            format!("{} #{}", project.name, number(pull, "/number")),
            text(pull, "/author/login"),
            text(pull, "/headRefName"),
        ]))
        .side(joined([size(pull), fmt::ago(now(), time(pull, "/updatedAt"))]))
        .tone(state(pull).1)
        .to(format!("pull/{}/{}", project.id, number(pull, "/number")));
    dress(row, pull)
}

fn act(name: &str, verb: &str, at: &(Project, u64)) -> Action {
    Action::new(name, format!("pull.{verb}"))
        .arg("project", &at.0.id)
        .arg("number", at.1.to_string())
}

fn choices(of: Ways) -> impl Iterator<Item = (String, String)> {
    of.iter().map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
}

fn merge(at: &(Project, u64), pull: &Value, forge: &dyn Forge) -> Action {
    let action = act("Merge", "merge", at).tone(Tone::Good);
    if forge.ways().is_empty() {
        let base = text(pull, "/baseRefName");
        return if base == "main" {
            action.input(super::switch("guarded", "Yes, merge into main", false))
        } else {
            action.confirm(format!("Merge this into {base}?"))
        };
    }
    action
        .input(Input::choice("how", "How", choices(forge.ways())))
        .input(super::switch("delete", "Delete the branch afterwards", true))
        .input(super::switch("auto", "Wait for the checks to pass", false))
}

fn open_actions(at: &(Project, u64), pull: &Value, forge: &dyn Forge) -> Vec<Action> {
    let mut out = Vec::new();
    if !forge.verdicts().is_empty() {
        out.push(
            act("Review", "review", at)
                .input(Input::choice("how", "Verdict", choices(forge.verdicts())))
                .input(area("text", "Comment")),
        );
    }
    if yes(pull, "/isDraft") {
        out.extend(forge.tends().then(|| act("Mark ready", "ready", at)));
    } else {
        out.push(merge(at, pull, forge));
    }
    if forge.tends() {
        out.push(act("Update branch", "update", at));
        out.push(
            act("Close", "close", at)
                .confirm("Close this pull request without merging it?")
                .tone(Tone::Bad),
        );
    }
    out
}

fn actions(at: &(Project, u64), pull: &Value, forge: &dyn Forge) -> Vec<Action> {
    let ask = area("text", "What should the agent do?").value("Look at this pull request and address what is open.");
    let mut out = vec![act("Start a thread", "thread", at).input(ask)];
    match text(pull, "/state").as_str() {
        "OPEN" => out.extend(open_actions(at, pull, forge)),
        "CLOSED" if forge.tends() => out.push(act("Reopen", "reopen", at)),
        _ => {}
    }
    out.push(act("Comment", "comment", at).input(area("text", "Comment")));
    out.push(Action::new(format!("Open on {}", forge.name()), "pull.link").arg("link", text(pull, "/url")));
    out
}

fn talk(pull: &Value) -> Vec<Block> {
    let mut said: Vec<(u64, Row, String)> = Vec::new();
    for note in many(pull, "/comments") {
        let at = time(note, "/createdAt");
        let row = Row::new(Glyph::Chat, text(note, "/author/login")).side(fmt::ago(now(), at));
        said.push((at, row, text(note, "/body")));
    }
    for review in many(pull, "/reviews") {
        let at = time(review, "/submittedAt");
        let row = Row::new(Glyph::Check, text(review, "/author/login")).side(fmt::ago(now(), at));
        let row = match text(review, "/state").as_str() {
            "APPROVED" => row.tag("Approved", Tone::Good),
            "CHANGES_REQUESTED" => row.tag("Changes requested", Tone::Bad),
            _ => row.tag("Reviewed", Tone::Plain),
        };
        said.push((at, row, text(review, "/body")));
    }
    said.sort_by_key(|(at, ..)| *at);
    let mut out = Vec::new();
    for (_, row, body) in said {
        out.push(row.into());
        if !body.trim().is_empty() {
            out.push(Block::Markdown { text: body });
        }
    }
    if out.is_empty() {
        out.push(empty("Nobody has said anything yet"));
    }
    out
}

fn summary(pull: &Value) -> Vec<Block> {
    let names = |at: &str, key: &str| {
        let all = many(pull, at).iter().map(|v| text(v, key));
        all.filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ")
    };
    let head = Row::new(
        Glyph::Branch,
        format!("{} into {}", text(pull, "/headRefName"), text(pull, "/baseRefName")),
    )
    .about(joined([
        text(pull, "/author/login"),
        format!("updated {}", fmt::ago(now(), time(pull, "/updatedAt"))),
    ]))
    .side(joined([
        size(pull),
        match number(pull, "/changedFiles") {
            1 => "1 file".to_owned(),
            n => format!("{n} files"),
        },
    ]))
    .tone(state(pull).1);
    let mut head = dress(head, pull);
    if text(pull, "/mergeable") == "CONFLICTING" {
        head = head.tag("Conflicts", Tone::Bad);
    }
    let mut out = vec![head.into()];
    for (label, at, key) in [
        ("Reviewers", "/reviewRequests", "/login"),
        ("Assigned to", "/assignees", "/login"),
        ("Labels", "/labels", "/name"),
    ] {
        let found = names(at, key);
        if !found.is_empty() {
            out.push(Row::new(Glyph::Person, label).side(found).into());
        }
    }
    let body = text(pull, "/body");
    out.push(if body.trim().is_empty() {
        empty("No description")
    } else {
        Block::Markdown { text: body }
    });
    out.push(section("Conversation", ""));
    out.extend(talk(pull));
    out
}

fn check_rows(pull: &Value) -> Vec<Block> {
    let row = |check: &Value| {
        let name = [text(check, "/name"), text(check, "/context")].concat();
        let tone = verdict(check);
        let word = match tone {
            Tone::Good => "Passed",
            Tone::Warn => "Running",
            _ => "Failed",
        };
        let link = [text(check, "/detailsUrl"), text(check, "/targetUrl")].concat();
        let mut row = Row::new(Glyph::Check, name)
            .about(text(check, "/workflowName"))
            .tone(tone)
            .tag(word, tone);
        row.link = Some(link).filter(|l| l.starts_with("https://"));
        row.into()
    };
    let all: Vec<Block> = many(pull, "/statusCheckRollup").iter().map(row).collect();
    if all.is_empty() {
        vec![empty("This pull request has no checks")]
    } else {
        all
    }
}

fn commit_rows(pull: &Value) -> Vec<Block> {
    let row = |c: &Value| {
        let id = text(c, "/oid");
        Row::new(Glyph::Branch, text(c, "/messageHeadline"))
            .about(text(c, "/authors/0/login"))
            .side(format!(
                "{} · {}",
                id.get(..7).unwrap_or(&id),
                fmt::ago(now(), time(c, "/committedDate"))
            ))
            .into()
    };
    many(pull, "/commits").iter().map(row).collect()
}

impl Hub {
    pub(super) fn ask_all(
        &self,
        ask: impl Fn(&dyn Forge) -> Result<Vec<Value>, shed_ui_forge::Error> + Sync,
    ) -> Vec<(Project, Result<Vec<Value>, Error>)> {
        let projects = self.world().projects.clone();
        let ask = &ask;
        std::thread::scope(|scope| {
            let asked: Vec<_> = projects
                .into_iter()
                .filter_map(|p| Some((self.forge_of(Path::new(&p.path))?, p)))
                .map(|(forge, p)| (p, scope.spawn(move || ask(forge.as_ref()))))
                .collect();
            asked
                .into_iter()
                .map(|(p, work)| match work.join() {
                    Ok(said) => (p, said.map_err(Error::from)),
                    Err(_) => (p, fail("The site did not answer")),
                })
                .collect()
        })
    }

    pub(super) fn at_project(&self, id: &str) -> Result<(Project, PathBuf), Error> {
        let project = self.world().project(id)?.clone();
        let dir = PathBuf::from(&project.path);
        Ok((project, dir))
    }

    pub(super) fn pulls_page(&self, kind: &str) -> Page {
        let kind = if kind.is_empty() { "open" } else { kind };
        let mut found: Vec<(u64, Row)> = Vec::new();
        let mut blocks = Vec::new();
        let asked = self.ask_all(|forge| forge.pulls(kind));
        let none = asked.is_empty();
        for (project, pulls) in asked {
            match pulls {
                Ok(pulls) => found.extend(pulls.iter().map(|p| (time(p, "/updatedAt"), listed(&project, p)))),
                Err(e) => blocks.push(Row::new(Glyph::Alert, &project.name).about(e.0).tone(Tone::Bad).into()),
            }
        }
        found.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        blocks.extend(found.into_iter().map(|(_, row)| row.into()));
        if none {
            blocks.push(empty(
                "None of your projects is on a site with pull requests. Add one under Settings, Source control.",
            ));
        } else if blocks.is_empty() {
            blocks.push(empty("Nothing here"));
        }
        Page {
            title: "Pull requests".into(),
            tabs: tabs("pulls", kind, &KINDS),
            blocks,
            refresh: 60,
            ..Page::default()
        }
    }

    pub(super) fn pull_page(&self, rest: &str) -> Result<Page, Error> {
        let (id, rest) = halves(rest);
        let (number, tab) = halves(rest);
        let number = super::whole(number)?;
        let tab = if tab.is_empty() { "talk" } else { tab };
        let (project, dir) = self.at_project(id)?;
        let forge = self.forge_at(&dir)?;
        let pull = forge.pull(number)?;
        let mut blocks = Vec::new();
        let link = text(&pull, "/url");
        let world = self.world();
        let linked = world
            .threads
            .values()
            .map(|l| &l.record.thread)
            .filter(|t| t.pull_request.as_ref() == Some(&link));
        for thread in linked {
            let mut row = Row::new(Glyph::Chat, &thread.title).about("Thread on this pull request");
            row.thread = Some(thread.id.clone());
            blocks.push(row.into());
        }
        drop(world);
        blocks.extend(match tab {
            "checks" => check_rows(&pull),
            "commits" => commit_rows(&pull),
            "files" => vec![Block::Diff {
                text: forge.diff(number)?,
            }],
            _ => summary(&pull),
        });
        let at = (project, number);
        Ok(Page {
            title: text(&pull, "/title"),
            about: format!("{} #{number}", at.0.name),
            back: Some("pulls/open".into()),
            tabs: tabs(
                &format!("pull/{id}/{number}"),
                tab,
                &[
                    ("talk", "Conversation"),
                    ("files", "Files"),
                    ("checks", "Checks"),
                    ("commits", "Commits"),
                ],
            ),
            actions: actions(&at, &pull, forge.as_ref()),
            blocks,
            refresh: 30,
            ..Page::default()
        })
    }

    pub(super) fn pull_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        if verb == "link" {
            return Ok(Outcome {
                link: args.some("link"),
                ..Outcome::default()
            });
        }
        let (project, dir) = self.at_project(args.need("project")?)?;
        let number = args.number("number")?;
        let forge = self.forge_at(&dir)?;
        let step = match verb {
            "thread" => return self.pull_thread(&project, forge.as_ref(), number, args.need("text")?),
            "comment" => Move::Comment(args.need("text")?),
            "review" => {
                let how = args.get("how");
                if how != "approve" {
                    args.need("text")?;
                }
                let text = args.get("text");
                Move::Review { how, text }
            }
            "merge" => Move::Merge(Merge {
                how: args.some("how").map_or("squash", |_| args.get("how")),
                delete: args.on("delete"),
                auto: args.on("auto"),
                guarded: args.on("guarded"),
            }),
            "ready" => Move::Ready,
            "update" => Move::Update,
            "close" => Move::Close,
            "reopen" => Move::Reopen,
            _ => return unknown(),
        };
        forge.change(number, step)?;
        Ok(done("Done"))
    }

    fn pull_thread(
        self: &Arc<Self>,
        project: &Project,
        forge: &dyn Forge,
        number: u64,
        ask: &str,
    ) -> Result<Outcome, Error> {
        let pull = forge.pull(number)?;
        let link = text(&pull, "/url");
        let start = StartThread {
            project: project.id.clone(),
            text: format!("Pull request #{number}: {} ({link})\n\n{ask}", text(&pull, "/title")),
            worktree: true,
            ..self.starting(project)?
        };
        let seat = Seat::Pull {
            number,
            branch: text(&pull, "/headRefName"),
            link,
        };
        let Reply::Thread { thread } = self.start_on(start, seat)? else {
            return fail("The thread did not start");
        };
        Ok(Outcome {
            thread: Some(thread.id),
            ..Outcome::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_failing_check_outweighs_the_ones_that_pass_or_run() {
        let pull = json!({"state": "OPEN", "reviewDecision": "APPROVED", "statusCheckRollup": [
            {"conclusion": "SUCCESS"}, {"conclusion": "", "status": "IN_PROGRESS"}, {"state": "FAILURE"}]});
        let count = checks(&pull);
        assert_eq!((count.good, count.waiting, count.bad), (1, 1, 1));
        let row = dress(Row::new(Glyph::Pull, "x"), &pull);
        let tags: Vec<&str> = row.tags.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(tags, ["Open", "Approved", "1 failing"]);
    }
}
