use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::patched::{Piece, patch};
use super::rest::Rest;
use super::{Can, Forge, Merge, Move, Note, Site, Ways, checked, got, many, number_in, set, text, yes};
use crate::{Error, borrow, fail};

pub const WEB: &str = "https://cursor.com/codebase";
const API: &str = "https://api.cursor.com";
const NEXT: (&str, &str) = ("pageToken", "/nextPageToken");

/// A repository on Cursor Origin.
pub struct Cursor {
    rest: Rest,
    repo: String,
}

/// The site as its API is reached.
pub fn api(site: &Site) -> Site {
    let web = if site.web.trim_end_matches('/') == WEB {
        API.to_owned()
    } else {
        site.web.clone()
    };
    Site { web, ..site.clone() }
}

fn number(from: &Value, at: &str) -> u64 {
    match super::number(from, at) {
        0 => text(from, at).parse().unwrap_or(0),
        n => n,
    }
}

fn author(from: &Value) -> Value {
    let places = [
        "/user/handle",
        "/user/email",
        "/user/displayName",
        "/app/displayName",
        "/serviceAccount/displayName",
        "/app/id",
        "/serviceAccount/id",
    ];
    let names = places.map(|at| text(from, &format!("/author{at}")).trim().to_owned());
    json!({"login": names.into_iter().find(|n| !n.is_empty()).unwrap_or_default()})
}

fn state(from: &Value) -> &'static str {
    let said = text(from, "/state");
    if yes(from, "/merged") || !text(from, "/mergedAt").is_empty() || said == "merged" {
        "MERGED"
    } else if said == "closed" {
        "CLOSED"
    } else {
        "OPEN"
    }
}

fn shaped(from: &Value) -> Value {
    let at = |key: &str| Some(text(from, key)).filter(|t| !t.is_empty());
    let version = got(from, "/version");
    let clash = text(&version, "/potentialMergeCommit/state") == "merge_conflict"
        && got(&version, "/headSha") == got(from, "/head/sha")
        && state(from) == "OPEN";
    json!({
        "number": number(from, "/number"), "title": got(from, "/title"), "body": got(from, "/body"),
        "state": state(from), "isDraft": yes(from, "/draft"), "headRefName": got(from, "/head/ref"),
        "baseRefName": got(from, "/base/ref"), "headRefOid": got(from, "/head/sha"), "isCrossRepository": false,
        "createdAt": at("/createdAt"), "updatedAt": at("/updatedAt").or_else(|| at("/createdAt")),
        "url": got(from, "/webUrl"), "author": author(from), "labels": many(from, "/labels"),
        "additions": number(from, "/additions"), "deletions": number(from, "/deletions"),
        "changedFiles": number(from, "/changedFiles"), "mergeable": if clash { "CONFLICTING" } else { "" },
    })
}

fn on_a_line(from: &Value) -> bool {
    !text(from, "/thread/path").is_empty()
}

fn note(from: &Value) -> Value {
    json!({"author": author(from), "body": got(from, "/body"), "createdAt": got(from, "/createdAt")})
}

fn remark(from: &Value) -> Value {
    let mut out = note(from);
    let line = number(from, "/thread/endLine").max(number(from, "/thread/startLine"));
    set(&mut out, "path", got(from, "/thread/path"));
    set(&mut out, "line", line);
    set(&mut out, "old", text(from, "/thread/side") == "left");
    set(&mut out, "thread", got(from, "/thread/id"));
    out
}

fn review(from: &Value) -> Value {
    let dropped = !text(from, "/dismissal/dismissedAt").is_empty();
    let state = match text(from, "/verdict").as_str() {
        "approve" if !dropped => "APPROVED",
        "request_changes" if !dropped => "CHANGES_REQUESTED",
        _ => "COMMENTED",
    };
    json!({"author": author(from), "body": got(from, "/body"), "submittedAt": got(from, "/submittedAt"), "state": state})
}

fn commit(from: &Value) -> Value {
    let said = text(from, "/commit/message");
    let at = ["/commit/committer/date", "/commit/author/date"].map(|at| text(from, at));
    json!({"oid": got(from, "/sha"), "messageHeadline": said.lines().next().unwrap_or_default(),
           "committedDate": at.into_iter().find(|t| !t.is_empty())})
}

fn check(from: &Value) -> Value {
    json!({"name": got(from, "/name"), "state": checked(from), "workflowName": got(from, "/output/title"),
           "detailsUrl": got(from, "/detailsUrl")})
}

fn piece(from: &Value) -> Piece {
    Piece {
        was: text(from, "/previousFilename"),
        path: text(from, "/filename"),
        status: text(from, "/status"),
        hunks: from.pointer("/patch").and_then(Value::as_str).map(str::to_owned),
    }
}

impl Cursor {
    pub fn new(site: &Site, repo: &str) -> Self {
        let rest = Rest::new(&api(site));
        let repo = repo.to_owned();
        Self { rest, repo }
    }

    fn at(&self, rest: &str) -> String {
        let repo: Vec<String> = self.repo.split('/').map(escaped).collect();
        format!("/v1/origin/repos/{}{rest}", repo.join("/"))
    }

    fn all(&self, rest: &str, key: &str) -> Result<Vec<Value>, Error> {
        let joint = if rest.contains('?') { '&' } else { '?' };
        self.rest
            .all(&self.at(&format!("{rest}{joint}pageSize=100")), key, NEXT)
    }

    fn raw(&self, number: u64) -> Result<Value, Error> {
        self.rest.get(&self.at(&format!("/pulls/{number}")))
    }

    fn put(&self, method: Method, number: u64, rest: &str, ask: &Value) -> Result<(), Error> {
        let at = self.at(&format!("/pulls/{number}{rest}"));
        self.rest.send(method, &at, ask).map(drop)
    }

    fn merge(&self, id: u64, merge: Merge<'_>) -> Result<(), Error> {
        let below = number(&self.raw(id)?, "/stack/parentPullRequest/number");
        if below > 0 && state(&self.raw(below)?) == "OPEN" {
            return fail(format!(
                "It builds on #{below}, and merging it would merge both. Merge #{below} first"
            ));
        }
        let how = if merge.how == "merge" { "merge" } else { "squash" };
        self.put(Method::POST, id, "/merge", &json!({"mergeMethod": how}))
    }

    fn review(&self, number: u64, (how, said): (&str, &str), notes: &[Note]) -> Result<(), Error> {
        let note = |n: &Note| {
            let side = if n.new.is_some() { "right" } else { "left" };
            json!({"body": n.text, "inline": {"path": n.path, "side": side, "startLine": n.line(), "endLine": n.line()}})
        };
        let notes: Vec<Value> = notes.iter().map(note).collect();
        let ask = json!({"verdict": how.replace('-', "_"), "body": said, "comments": notes});
        self.put(Method::POST, number, "/reviews", &ask)
    }
}

impl Forge for Cursor {
    fn name(&self) -> &'static str {
        "Cursor Origin"
    }

    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let filter = match kind {
            "review" => return Ok(Vec::new()),
            "mine" => {
                let me = Some(&self.rest.web).filter(|web| *web == API);
                let Some(mail) = me.and_then(|_| borrow::mail_at_origin()) else {
                    return Ok(Vec::new());
                };
                format!("state=open&author={}", escaped(&mail))
            }
            "merged" | "closed" => format!("state={kind}"),
            _ => "state=open".to_owned(),
        };
        let at = self.at(&format!("/pulls?{filter}&sortBy=updated&pageSize=50"));
        let mut found: Vec<Value> = self.rest.inside(&at, "/pullRequests")?.iter().map(shaped).collect();
        if matches!(kind, "merged" | "closed") {
            found.retain(|p| text(p, "/state").to_lowercase() == kind);
        }
        Ok(found)
    }

    fn pull(&self, number: u64) -> Result<Value, Error> {
        let pull = self.raw(number)?;
        let mut out = shaped(&pull);
        let at = format!("/pulls/{number}");
        let reviews = self.all(&format!("{at}/reviews"), "/reviews")?;
        let reviews: Vec<Value> = reviews.iter().map(review).collect();
        set(&mut out, "reviewDecision", super::decision(&reviews));
        set(&mut out, "reviews", reviews);
        let mut said = self.all(&format!("{at}/comments"), "/comments")?;
        said.retain(|c| !on_a_line(c));
        set(&mut out, "comments", said.iter().map(note).collect::<Vec<_>>());
        let runs = format!("/commits/{}/check-runs", escaped(&text(&pull, "/head/sha")));
        let runs = self.all(&runs, "/checkRuns").unwrap_or_default();
        set(
            &mut out,
            "statusCheckRollup",
            runs.iter().map(check).collect::<Vec<_>>(),
        );
        let commits = self.all(&format!("{at}/commits"), "/commits")?;
        set(&mut out, "commits", commits.iter().map(commit).collect::<Vec<_>>());
        Ok(out)
    }

    fn diff(&self, number: u64) -> Result<String, Error> {
        let files = self.all(&format!("/pulls/{number}/files"), "/files")?;
        Ok(patch(files.iter().map(piece)))
    }

    fn remarks(&self, number: u64) -> Result<Vec<Value>, Error> {
        let mut said = self.all(&format!("/pulls/{number}/comments"), "/comments")?;
        said.retain(on_a_line);
        Ok(said.iter().map(remark).collect())
    }

    fn answer(&self, number: u64, thread: &str, said: &str) -> Result<(), Error> {
        let ask = json!({"body": said, "threadId": thread});
        self.put(Method::POST, number, "/comments", &ask)
    }

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        let edit = |ask: Value| self.put(Method::PATCH, number, "", &ask);
        match step {
            Move::Comment(said) => self.put(Method::POST, number, "/comments", &json!({"body": said})),
            Move::Review { how, text, notes, .. } => self.review(number, (how, text), notes),
            Move::Merge(merge) => self.merge(number, merge),
            Move::Edit(words) => edit(words.under("title", "body")),
            Move::Ready => edit(json!({"draft": false})),
            Move::Close => edit(json!({"state": "closed"})),
            Move::Reopen => edit(json!({"state": "open"})),
            Move::Base(_) => fail("Cursor Origin does not move a pull request to another branch"),
            Move::Ask { .. } => fail("Cursor Origin does not say who could review it"),
            Move::Update => fail("Cursor Origin does not update a branch. Ask the thread to do it"),
            Move::Allow => fail("Cursor Origin asks for no such yes"),
        }
    }

    fn propose(&self, branch: &str, title: &str, body: &str) -> Result<String, Error> {
        let about = self.rest.get(&self.at(""))?;
        let ask = json!({"title": title, "body": body, "head": branch, "base": got(&about, "/defaultBranch"),
                         "draft": false});
        let made = self.rest.send(Method::POST, &self.at("/pulls"), &ask)?;
        Ok(text(&made, "/webUrl"))
    }

    fn standing(&self, link: Option<&str>, branch: &str) -> Option<Value> {
        let pull = if let Some(link) = link {
            self.raw(number_in(link)?).ok()?
        } else {
            let at = self.at("/pulls?state=all&sortBy=updated&pageSize=100");
            let all = self.rest.inside(&at, "/pullRequests").ok()?;
            all.into_iter().find(|p| text(p, "/head/ref") == branch)?
        };
        Some(shaped(&pull))
    }

    fn head_of(&self, _: u64, branch: &str) -> String {
        format!("refs/heads/{branch}")
    }

    fn ways(&self) -> Ways {
        &[("squash", "Squash into one commit"), ("merge", "Merge commit")]
    }

    fn merges_stacks(&self) -> bool {
        false
    }

    fn can(&self) -> &'static [Can] {
        &[Can::Ready, Can::Close, Can::Reopen]
    }
}
