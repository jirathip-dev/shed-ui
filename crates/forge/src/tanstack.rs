use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::rest::{Rest, side_by_side};
use super::{
    Can, Forge, Merge, Move, Note, Step, Ways, checked, git, got, many, number, number_in, people, person, set, text,
    with, yes,
};
use crate::{Error, fail};

const NEXT: (&str, &str) = ("cursor", "/next");
const WHOLE: usize = 32;
const PRIVATE: &str = ".private";

/// A repository on this site.
pub struct TanStack {
    rest: Rest,
    dir: PathBuf,
    repo: String,
}

/// The owner and name without the mark in front of the owner, and of the public one of a pair.
pub fn bare(repo: &str) -> &str {
    let repo = repo.trim_start_matches('@');
    repo.strip_suffix(PRIVATE).unwrap_or(repo)
}

fn seconds(from: &Value, at: &str) -> u64 {
    number(from, at) / 1000
}

fn seen(from: &Value) -> bool {
    matches!(text(from, "/moderation").as_str(), "" | "visible")
}

fn branch(head: &str) -> &str {
    let head = head.strip_prefix("refs/heads/").unwrap_or(head);
    head.split_once(':').map_or(head, |(_, branch)| branch)
}

fn note(from: &Value) -> Value {
    json!({"author": person(from, "/author"), "body": got(from, "/comment"), "createdAt": seconds(from, "/at")})
}

fn review(from: &Value) -> Value {
    let state = match text(from, "/review").as_str() {
        "approved" => "APPROVED",
        "changes_requested" => "CHANGES_REQUESTED",
        _ => "COMMENTED",
    };
    json!({"author": person(from, "/author"), "body": got(from, "/comment"), "submittedAt": seconds(from, "/at"),
           "state": state})
}

fn checks(runs: &[Value]) -> Vec<Value> {
    let mut newest: BTreeMap<String, (u64, &Value)> = BTreeMap::new();
    for run in runs.iter().filter(|r| text(r, "/view") != "superseded") {
        let at = number(run, "/startedAt").max(number(run, "/completedAt"));
        let held = newest.entry(text(run, "/name")).or_insert((at, run));
        if at > held.0 {
            *held = (at, run);
        }
    }
    let check = |(name, (_, run)): (String, (u64, &Value))| {
        let about = text(run, "/summary");
        json!({"name": name, "state": checked(run), "detailsUrl": got(run, "/url"),
               "workflowName": about.lines().next().unwrap_or_default().trim_start_matches(['#', ' '])})
    };
    newest.into_iter().map(check).collect()
}

fn remarks(thread: &Value) -> Vec<Value> {
    let said = |c: &Value| {
        let mut out = note(c);
        set(&mut out, "path", got(thread, "/path"));
        set(&mut out, "line", got(thread, "/line"));
        set(&mut out, "old", text(thread, "/side") == "old");
        set(&mut out, "thread", number(thread, "/id").to_string());
        out
    };
    many(thread, "/comments").iter().map(said).collect()
}

impl TanStack {
    pub fn new(rest: Rest, dir: &Path, repo: &str) -> Self {
        let (dir, repo) = (dir.to_owned(), bare(repo).to_owned());
        Self { rest, dir, repo }
    }

    fn at(&self, rest: &str) -> String {
        let repo: Vec<String> = self.repo.split('/').map(escaped).collect();
        format!("/api/v1/repos/{}{rest}", repo.join("/"))
    }

    fn page(&self, kind: &str, number: u64) -> String {
        format!("{}/@{}/{kind}/{number}", self.rest.web, self.repo)
    }

    fn shaped(&self, from: &Value, kind: &str) -> Value {
        let number = number(from, "/number");
        let state = text(from, "/state").to_uppercase();
        let clash = state == "OPEN" && got(from, "/mergeable") == Value::Bool(false);
        let made = seconds(from, "/createdAt");
        let labels = many(from, "/labels").iter();
        let own = text(from, "/headRepo");
        let elsewhere = !own.is_empty() && bare(&own).to_lowercase() != self.repo.to_lowercase();
        let head = text(from, "/head");
        let head = if head.starts_with("refs/pull/") {
            format!("pr-{number}")
        } else {
            branch(&head).to_owned()
        };
        json!({
            "number": number, "title": got(from, "/title"), "body": got(from, "/body"), "state": state,
            "isDraft": yes(from, "/draft"), "headRefName": head,
            "baseRefName": text(from, "/base"), "headRefOid": got(from, "/headSha"),
            "isCrossRepository": elsewhere, "createdAt": made, "updatedAt": made, "url": self.page(kind, number),
            "author": person(from, "/author"), "changedFiles": got(from, "/changedFiles"),
            "labels": labels.map(|l| json!({"name": l})).collect::<Vec<_>>(),
            "mergeable": if clash { "CONFLICTING" } else { "" }, "assignees": people(from, "/assignees"),
            "reviewRequests": people(from, "/reviewRequests"),
        })
    }

    fn raw(&self, number: u64) -> Result<Value, Error> {
        self.rest.get(&self.at(&format!("/pulls/{number}")))
    }

    fn put(&self, method: Method, rest: &str, ask: &Value) -> Result<(), Error> {
        self.rest.send(method, &self.at(rest), ask).map(drop)
    }

    fn named(&self, what: &str, filter: &str) -> Result<Vec<Value>, Error> {
        let at = self.at(&format!("/{what}?{filter}"));
        let mut found = self.rest.inside(&at, "/items")?;
        found.retain(seen);
        Ok(found)
    }

    fn timeline(&self, number: u64) -> Result<Vec<Value>, Error> {
        let at = self.at(&format!("/issues/{number}"));
        let mut said = self.rest.all(&at, "/timeline", NEXT)?;
        said.retain(|e| seen(e) && !got(e, "/id").is_null() && got(e, "/path").is_null());
        Ok(said)
    }

    fn merge(&self, number: u64, merge: Merge<'_>) -> Result<(), Error> {
        let how = if merge.how == "merge" { "merge" } else { "squash" };
        let mut ask = json!({"merge_method": how});
        if merge.auto {
            return self.put(Method::PUT, &format!("/pulls/{number}/auto-merge"), &ask);
        }
        if let Some(head) = merge.head {
            set(&mut ask, "sha", head);
        }
        self.put(Method::PUT, &format!("/pulls/{number}/merge"), &ask)
    }

    fn review(&self, number: u64, (how, said): (&str, &str), notes: &[Note]) -> Result<(), Error> {
        let verdict = match how {
            "approve" => "approved",
            "request-changes" => "changes_requested",
            _ => "commented",
        };
        let head = got(&self.raw(number)?, "/headSha");
        let note = |n: &Note| {
            json!({"path": n.path, "side": if n.new.is_some() { "new" } else { "old" }, "line": n.line(),
                   "commitId": head, "body": n.text})
        };
        let notes: Vec<Value> = notes.iter().map(note).collect();
        let ask = json!({"verdict": verdict, "body": said, "comments": notes});
        self.put(Method::POST, &format!("/pulls/{number}/reviews"), &ask)
    }

    fn say(&self, number: u64, said: &str) -> Result<(), Error> {
        self.put(
            Method::POST,
            &format!("/issues/{number}/comments"),
            &json!({"body": said}),
        )
    }

    fn state(&self, what: &str, number: u64, state: &str) -> Result<(), Error> {
        self.put(Method::PATCH, &format!("/{what}/{number}"), &json!({"state": state}))
    }

    fn ask(&self, number: u64, how: &str, names: &[String]) -> Result<(), Error> {
        if names.is_empty() {
            return Ok(());
        }
        let at = format!("/pulls/{number}/reviewers");
        self.put(Method::POST, &at, &with(json!({}), how, names))
    }
}

impl Forge for TanStack {
    fn name(&self) -> &'static str {
        "TanStack Source"
    }

    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let filter = match kind {
            "review" | "mine" if !self.rest.signed() => return Ok(Vec::new()),
            "review" => "state=open&reviewRequested=@me",
            "mine" => "state=open&author=@me",
            "merged" | "closed" => "state=closed",
            _ => "state=open",
        };
        let mut found = self.named("pulls", filter)?;
        if matches!(kind, "merged" | "closed") {
            found.retain(|p| text(p, "/state") == kind);
            return Ok(found.iter().map(|p| self.shaped(p, "pull")).collect());
        }
        let near = found.len().min(WHOLE);
        let (near, _) = found.split_at_mut(near);
        let whole = side_by_side(near, |p| self.raw(number(p, "/number")).ok());
        for (row, whole) in near.iter_mut().zip(whole) {
            *row = whole.unwrap_or_else(|| row.clone());
        }
        Ok(found.iter().map(|p| self.shaped(p, "pull")).collect())
    }

    fn pull(&self, number: u64) -> Result<Value, Error> {
        let pull = self.raw(number)?;
        let mut out = self.shaped(&pull, "pull");
        let (reviewed, said): (Vec<Value>, Vec<Value>) = self
            .timeline(number)?
            .into_iter()
            .partition(|e| !got(e, "/review").is_null());
        let reviews: Vec<Value> = reviewed.iter().map(review).collect();
        set(&mut out, "reviewDecision", super::decision(&reviews));
        set(&mut out, "reviews", reviews);
        set(&mut out, "comments", said.iter().map(note).collect::<Vec<_>>());
        let runs = self.at(&format!("/check-runs?sha={}", escaped(&text(&pull, "/headSha"))));
        let runs = self.rest.list(&runs).unwrap_or_default();
        set(&mut out, "statusCheckRollup", checks(&runs));
        let commit = |c: &Value| {
            json!({"oid": got(c, "/sha"), "messageHeadline": got(c, "/title"),
                   "committedDate": got(c, "/author/timestamp"), "authors": [person(c, "/author/name")]})
        };
        let commits = self
            .rest
            .inside(&self.at(&format!("/pulls/{number}/commits")), "/commits")?;
        set(&mut out, "commits", commits.iter().map(commit).collect::<Vec<_>>());
        Ok(out)
    }

    fn diff(&self, number: u64) -> Result<String, Error> {
        let said = self.rest.get(&self.at(&format!("/pulls/{number}/diff")))?;
        let patch = text(&said, "/patch");
        if patch.is_empty() && !yes(&said, "/available") {
            return fail("TanStack Source does not show this change");
        }
        Ok(patch)
    }

    fn remarks(&self, number: u64) -> Result<Vec<Value>, Error> {
        let threads = self.rest.list(&self.at(&format!("/pulls/{number}/comments")))?;
        Ok(threads.iter().flat_map(remarks).collect())
    }

    fn answer(&self, number: u64, thread: &str, said: &str) -> Result<(), Error> {
        let to: u64 = thread
            .parse()
            .map_err(|_| Error("That conversation is not known".into()))?;
        let ask = json!({"replyTo": to, "body": said});
        self.put(Method::POST, &format!("/pulls/{number}/comments"), &ask)
    }

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        let at = format!("/pulls/{number}");
        match step {
            Move::Comment(said) => self.say(number, said),
            Move::Review { how, text, notes, .. } => self.review(number, (how, text), notes),
            Move::Merge(merge) => self.merge(number, merge),
            Move::Edit(words) => self.put(Method::PATCH, &at, &words.under("title", "body")),
            Move::Ask { add, drop } => {
                self.ask(number, "add", add)?;
                self.ask(number, "remove", drop)
            }
            Move::Ready => self.put(Method::PUT, &format!("{at}/ready"), &json!({})),
            Move::Update => {
                let head = got(&self.raw(number)?, "/headSha");
                let ask = json!({"rebase": false, "sha": head});
                self.put(Method::POST, &format!("{at}/update-branch"), &ask)
            }
            Move::Close => self.state("pulls", number, "closed"),
            Move::Reopen => self.state("pulls", number, "open"),
            Move::Base(_) => fail("TanStack Source does not move a pull request to another branch"),
            Move::Allow => fail("Let the workflows run on the site itself"),
        }
    }

    fn propose(&self, branch: &str, title: &str, body: &str) -> Result<String, Error> {
        let about = self.rest.get(&self.at(""))?;
        let mut ask = json!({"title": title, "head": branch, "base": got(&about, "/defaultBranch")});
        if !body.trim().is_empty() {
            set(&mut ask, "body", body);
        }
        let made = self.rest.send(Method::POST, &self.at("/pulls"), &ask)?;
        Ok(self.page("pull", number(&made, "/number")))
    }

    fn standing(&self, link: Option<&str>, name: &str) -> Option<Value> {
        let number = if let Some(link) = link {
            number_in(link)?
        } else {
            let of_state = |state: &str| {
                let all = self.named("pulls", &format!("state={state}")).ok()?;
                let found = all.iter().find(|p| branch(&text(p, "/head")) == name)?;
                Some(number(found, "/number"))
            };
            of_state("open").or_else(|| of_state("closed"))?
        };
        Some(self.shaped(&self.raw(number).ok()?, "pull"))
    }

    fn check_out(&self, at: &Path, number: u64, branch: &str) -> Result<(), Error> {
        let own = text(&self.raw(number)?, "/headRepo");
        if own.to_lowercase().ends_with(PRIVATE)
            && let Some(from) = git::beside(&self.dir, &self.repo, bare(&own), PRIVATE)
        {
            return git::take_from(at, &from, &format!("refs/heads/{branch}"), branch);
        }
        git::take(at, &self.head_of(number, branch), branch)
    }

    fn issues(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let filter = match kind {
            "assigned" | "mine" if !self.rest.signed() => return Ok(Vec::new()),
            "assigned" => "state=open&assignee=@me",
            "mine" => "state=open&author=@me",
            "closed" => "state=closed",
            _ => "state=open",
        };
        let found = self.named("issues", filter)?;
        Ok(found.iter().map(|i| self.shaped(i, "issues")).collect())
    }

    fn issue(&self, number: u64) -> Result<Value, Error> {
        let found = self.rest.get(&self.at(&format!("/issues/{number}")))?;
        let said: Vec<Value> = self.timeline(number)?.iter().map(note).collect();
        Ok(with(self.shaped(&found, "issues"), "comments", said))
    }

    fn report(&self, title: &str, body: &str) -> Result<u64, Error> {
        let mut ask = json!({"title": title});
        if !body.trim().is_empty() {
            set(&mut ask, "body", body);
        }
        let made = self.rest.send(Method::POST, &self.at("/issues"), &ask)?;
        Ok(number(&made, "/number"))
    }

    fn tend(&self, number: u64, step: Step<'_>) -> Result<(), Error> {
        match step {
            Step::Comment(said) => self.say(number, said),
            Step::Edit(words) => self.put(
                Method::PATCH,
                &format!("/issues/{number}"),
                &words.under("title", "body"),
            ),
            Step::Close => self.state("issues", number, "closed"),
            Step::Reopen => self.state("issues", number, "open"),
        }
    }

    fn ways(&self) -> Ways {
        &[("squash", "Squash into one commit"), ("merge", "Merge commit")]
    }

    fn can(&self) -> &'static [Can] {
        &[Can::Ask, Can::Ready, Can::Update, Can::Close, Can::Reopen, Can::Wait]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_of_an_owner_and_the_private_half_are_left_out() {
        assert_eq!(bare("@team/app"), "team/app");
        assert_eq!(bare("team/app.private"), "team/app");
        assert_eq!(branch("refs/heads/fix/login"), "fix/login");
        assert_eq!(branch("sam:fix"), "fix");
    }

    #[test]
    fn a_check_that_ran_again_counts_once() {
        let run = |name: &str, at: u64, end: &str, view: &str| json!({"name": name, "status": "completed", "conclusion": end, "startedAt": at, "view": view});
        let runs = [
            run("test", 1, "failure", ""),
            run("test", 2, "success", ""),
            run("test", 3, "failure", "superseded"),
            json!({"name": "lint", "status": "in_progress", "conclusion": null}),
        ];
        let found = checks(&runs);
        let states: Vec<String> = found.iter().map(|c| text(c, "/state")).collect();
        assert_eq!(states, ["PENDING", "SUCCESS"]);
    }
}
