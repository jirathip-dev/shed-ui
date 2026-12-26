use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Block, Glyph, Outcome, Page, Project, Reply, Row, Tone, fmt};

use super::moves::{actions, moved};
use super::patches::{patch_blocks, said_on_lines};
use super::views::List;
use super::{Doors, empty, halves, joined, section, stacks, tabs};
use crate::hub::{Hub, Seat};
use crate::review::Review;
use crate::{Error, fail, now};
use shed_ui_forge::{Forge, many, number, text, time, yes};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("pulls", |hub, rest| Ok(hub.list_page(&LIST, rest))),
        ("pull", |hub, rest| hub.pull_page(rest)),
    ],
    acts: &[],
};

const KINDS: [(&str, &str); 5] = [
    ("open", "Open"),
    ("review", "Needs your review"),
    ("mine", "Yours"),
    ("merged", "Merged"),
    ("closed", "Closed"),
];

pub const LIST: List = List {
    id: "pulls",
    title: "Pull requests",
    kinds: &KINDS,
    ask: |hub, kind| hub.ask_all(|forge| forge.pulls(kind).map(stacks::place_all)),
    row: listed,
    drafts: true,
};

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
    let place = text(pull, "/stack");
    let row = dress(row, pull);
    if place.is_empty() {
        row
    } else {
        row.tag(place, Tone::Plain)
    }
}

fn talk(pull: &Value, remarks: &[Value]) -> Vec<Block> {
    let mut said = said_on_lines(remarks);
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

fn summary(pull: &Value, remarks: &[Value]) -> Vec<Block> {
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
    out.extend(talk(pull, remarks));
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

fn file_blocks(forge: &dyn Forge, review: &Review, at: (&str, u64)) -> Result<Vec<Block>, Error> {
    let mut out = Vec::new();
    let remarks = forge.remarks(at.1).unwrap_or_else(|e| {
        let row = Row::new(Glyph::Alert, "What was said on lines could not be read").about(e.0);
        out.push(row.tone(Tone::Warn).into());
        Vec::new()
    });
    out.extend(patch_blocks(forge.diff(at.1)?, review, &remarks, at));
    Ok(out)
}

impl Hub {
    pub(super) fn ask_all(
        &self,
        ask: impl Fn(&dyn Forge) -> Result<Vec<Value>, shed_ui_forge::Error> + Sync,
    ) -> Vec<(Project, Result<Vec<Value>, Error>)> {
        let projects = self.places();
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
        let project = self.project_at(id)?;
        let dir = PathBuf::from(&project.path);
        Ok((project, dir))
    }

    pub(super) fn pull_page(&self, rest: &str) -> Result<Page, Error> {
        let (id, rest) = halves(rest);
        let (number, tab) = halves(rest);
        let (tab, more) = halves(tab);
        let number = super::whole(number)?;
        let tab = if tab.is_empty() { "talk" } else { tab };
        let (project, dir) = self.at_project(id)?;
        let forge = self.forge_at(&dir)?;
        let (pull, open) = std::thread::scope(|scope| {
            let open = scope.spawn(|| self.forge_at(&dir)?.pulls("open").map_err(Error::from));
            (forge.pull(number), open.join())
        });
        let pull = pull?;
        let open = open.ok().and_then(Result::ok).unwrap_or_default();
        let review = self.review(id, number);
        let now = text(&pull, "/headRefOid");
        let known = self.looked(id, number, &now);
        let mut blocks: Vec<Block> = moved(&pull, &known, (id, number)).into_iter().collect();
        let link = text(&pull, "/url");
        blocks.extend(self.linked_rows(&link));
        blocks.extend(match tab {
            "checks" => check_rows(&pull),
            "commits" => commit_rows(&pull),
            "files" => file_blocks(forge.as_ref(), &review, (id, number))?,
            "guide" => Vec::new(),
            _ => summary(&pull, &forge.remarks(number).unwrap_or_default()),
        });
        let at = (project, number);
        let mut page = Page {
            title: text(&pull, "/title"),
            about: format!("{} #{number}", at.0.name),
            back: Some("pulls/open".into()),
            tabs: tabs(
                &format!("pull/{id}/{number}"),
                tab,
                &[
                    ("talk", "Conversation"),
                    ("guide", "Guide"),
                    ("files", "Files"),
                    ("checks", "Checks"),
                    ("commits", "Commits"),
                ],
            ),
            actions: actions(&at, &pull, forge.as_ref(), (review.drafts.len(), &known)),
            blocks,
            refresh: 30,
            ..Page::default()
        };
        stacks::dress(&mut page, &open, forge.as_ref(), (id, number), tab == "talk");
        page.actions.extend(self.link_action(&link));
        if tab == "guide" {
            self.guide_page(&mut page, id, number, more, forge.as_ref());
        }
        Ok(page)
    }

    pub(super) fn pull_thread(
        self: &Arc<Self>,
        project: &Project,
        forge: &dyn Forge,
        number: u64,
        ask: &str,
    ) -> Result<Outcome, Error> {
        let pull = forge.pull(number)?;
        let link = text(&pull, "/url");
        let start = StartThread {
            project: Some(project.id.clone()),
            text: format!("Pull request #{number}: {} ({link})\n\n{ask}", text(&pull, "/title")),
            worktree: true,
            ..self.starting(Some(project))?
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
