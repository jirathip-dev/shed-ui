use std::path::{Path, PathBuf};

use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::rest::Rest;
use super::{Can, Forge, Merge, Move, Note, git, got, many, number, number_in, person, set, text, with, yes};
use crate::{Error, fail};

const NEXT: (&str, &str) = ("start", "/nextPageStart");

/// A repository on a Bitbucket server of one's own.
pub struct DataCenter {
    rest: Rest,
    dir: PathBuf,
    path: String,
}

/// Where the site keeps a repository that a git address names.
pub fn path(repo: &str) -> String {
    let repo = repo.strip_prefix("scm/").unwrap_or(repo);
    let (project, name) = repo.split_once('/').unwrap_or(("", repo));
    format!("projects/{project}/repos/{name}")
}

fn seconds(from: &Value, at: &str) -> u64 {
    number(from, at) / 1000
}

fn hunk_sizes(line: &str) -> Option<(u64, u64)> {
    let mut words = line.strip_prefix("@@ -")?.split(' ');
    let size = |part: &str| part.split_once(',').map_or(Some(1), |(_, n)| n.parse().ok());
    Some((size(words.next()?)?, size(words.next()?.strip_prefix('+')?)?))
}

fn as_git(patch: &str) -> String {
    let (mut old, mut new) = (0_u64, 0_u64);
    let mut out = String::with_capacity(patch.len());
    for line in patch.split_inclusive('\n') {
        if old > 0 || new > 0 {
            let kind = line.chars().next().unwrap_or(' ');
            old = old.saturating_sub(u64::from(!matches!(kind, '+' | '\\')));
            new = new.saturating_sub(u64::from(!matches!(kind, '-' | '\\')));
            out.push_str(line);
        } else if let Some(sizes) = hunk_sizes(line) {
            (old, new) = sizes;
            out.push_str(line);
        } else if ["diff --git ", "--- ", "+++ ", "Binary files "]
            .iter()
            .any(|h| line.starts_with(h))
        {
            let named = line.replacen("src://", "a/", 1);
            match named.rfind("dst://") {
                Some(at) => {
                    let (front, back) = named.split_at(at);
                    out.push_str(front);
                    out.push_str("b/");
                    out.push_str(back.trim_start_matches("dst://"));
                }
                None => out.push_str(&named),
            }
        } else {
            out.push_str(line);
        }
    }
    out
}

fn decision(pull: &Value) -> &'static str {
    let said: Vec<String> = many(pull, "/reviewers").iter().map(|r| text(r, "/status")).collect();
    if said.iter().any(|s| s == "NEEDS_WORK") {
        "CHANGES_REQUESTED"
    } else if !said.is_empty() && said.iter().all(|s| s == "APPROVED") {
        "APPROVED"
    } else {
        ""
    }
}

fn shaped(from: &Value) -> Value {
    let state = match text(from, "/state").as_str() {
        "OPEN" => "OPEN",
        "MERGED" => "MERGED",
        _ => "CLOSED",
    };
    let tried = got(from, "/properties/mergeResult");
    let clash = yes(&tried, "/current") && text(&tried, "/outcome") == "CONFLICTED";
    let waiting = many(from, "/reviewers")
        .iter()
        .filter(|r| !matches!(text(r, "/status").as_str(), "APPROVED" | "NEEDS_WORK"));
    json!({
        "number": number(from, "/id"), "title": got(from, "/title"), "body": got(from, "/description"), "state": state,
        "isDraft": yes(from, "/draft"), "headRefName": got(from, "/fromRef/displayId"),
        "baseRefName": got(from, "/toRef/displayId"), "headRefOid": got(from, "/fromRef/latestCommit"),
        "isCrossRepository": got(from, "/fromRef/repository/id") != got(from, "/toRef/repository/id"),
        "createdAt": seconds(from, "/createdDate"), "updatedAt": seconds(from, "/updatedDate"),
        "url": got(from, "/links/self/0/href"), "author": person(from, "/author/user/name"),
        "mergeable": if clash { "CONFLICTING" } else { "" }, "reviewDecision": decision(from),
        "reviewRequests": waiting.map(|r| person(r, "/user/name")).collect::<Vec<_>>(),
    })
}

fn all_said(comment: &Value, out: &mut Vec<Value>) {
    out.push(
        json!({"author": person(comment, "/author/name"), "body": got(comment, "/text"),
                    "createdAt": seconds(comment, "/createdDate")}),
    );
    for reply in many(comment, "/comments") {
        all_said(reply, out);
    }
}

fn talk(happened: &[Value]) -> [Vec<Value>; 3] {
    let (mut page, mut lines, mut reviews) = (Vec::new(), Vec::new(), Vec::new());
    let (mut seen, mut taken_back) = (Vec::new(), Vec::new());
    for one in happened {
        let (what, who) = (text(one, "/action"), text(one, "/user/name"));
        match what.as_str() {
            "UNAPPROVED" => taken_back.push(who),
            "APPROVED" | "REVIEWED" if !taken_back.contains(&who) => {
                let state = if what == "APPROVED" {
                    "APPROVED"
                } else {
                    "CHANGES_REQUESTED"
                };
                reviews.push(json!({"author": {"login": who}, "body": "", "state": state,
                                    "submittedAt": seconds(one, "/createdDate")}));
            }
            "COMMENTED" => {
                let comment = got(one, "/comment");
                let id = number(&comment, "/id");
                if text(one, "/commentAction") == "DELETED" || seen.contains(&id) {
                    continue;
                }
                seen.push(id);
                let own = got(&comment, "/anchor");
                let anchor = if own.is_null() { got(one, "/commentAnchor") } else { own };
                let mut said = Vec::new();
                all_said(&comment, &mut said);
                if anchor.is_null() {
                    page.append(&mut said);
                    continue;
                }
                for mut note in said {
                    set(&mut note, "path", got(&anchor, "/path"));
                    set(&mut note, "line", got(&anchor, "/line"));
                    set(&mut note, "old", text(&anchor, "/fileType") == "FROM");
                    set(&mut note, "thread", id.to_string());
                    lines.push(note);
                }
            }
            _ => {}
        }
    }
    [page, lines, reviews]
}

fn check(from: &Value) -> Value {
    let state = match text(from, "/state").as_str() {
        "SUCCESSFUL" => "SUCCESS",
        "INPROGRESS" => "PENDING",
        "FAILED" | "CANCELLED" => "FAILURE",
        _ => "NEUTRAL",
    };
    let name = Some(text(from, "/name")).filter(|n| !n.trim().is_empty());
    json!({"name": name.unwrap_or_else(|| text(from, "/key")), "state": state,
           "workflowName": got(from, "/description"), "detailsUrl": got(from, "/url")})
}

fn commit(from: &Value) -> Value {
    let said = text(from, "/message");
    json!({"oid": got(from, "/id"), "messageHeadline": said.lines().next().unwrap_or_default(),
           "committedDate": seconds(from, "/committerTimestamp"), "authors": [person(from, "/author/name")]})
}

fn named(names: &[String]) -> Value {
    names.iter().map(|n| json!({"user": {"name": n}})).collect()
}

fn reviewers(pull: &Value) -> Vec<String> {
    many(pull, "/reviewers").iter().map(|r| text(r, "/user/name")).collect()
}

impl DataCenter {
    pub fn new(rest: Rest, dir: &Path, repo: &str) -> Self {
        let all = path(repo);
        let path: Vec<String> = all.split('/').map(escaped).collect();
        let (dir, path) = (dir.to_owned(), path.join("/"));
        Self { rest, dir, path }
    }

    fn at(&self, rest: &str) -> String {
        self.on("api", rest)
    }

    fn on(&self, part: &str, rest: &str) -> String {
        format!("/rest/{part}/latest/{}{rest}", self.path)
    }

    fn all(&self, rest: &str) -> Result<Vec<Value>, Error> {
        self.rest.all(&self.at(&format!("{rest}?limit=100")), "/values", NEXT)
    }

    fn raw(&self, number: u64) -> Result<Value, Error> {
        self.rest.get(&self.at(&format!("/pull-requests/{number}")))
    }

    fn me(&self) -> Option<String> {
        self.rest
            .header("/rest/api/latest/application-properties", "x-ausername")
    }

    fn step(&self, number: u64, how: &str, more: Value) -> Result<(), Error> {
        let ask = with(more, "version", got(&self.raw(number)?, "/version"));
        let at = self.at(&format!("/pull-requests/{number}/{how}"));
        self.rest.send(Method::POST, &at, &ask).map(drop)
    }

    fn edit(&self, number: u64, change: Value, names: Option<&[String]>) -> Result<(), Error> {
        let pull = self.raw(number)?;
        let names = names.map_or_else(|| reviewers(&pull), <[String]>::to_vec);
        let ask = with(change, "reviewers", named(&names));
        let ask = with(ask, "version", got(&pull, "/version"));
        let at = self.at(&format!("/pull-requests/{number}"));
        self.rest.send(Method::PUT, &at, &ask).map(drop)
    }

    fn say(&self, number: u64, what: &Value) -> Result<(), Error> {
        let at = self.at(&format!("/pull-requests/{number}/comments"));
        self.rest.send(Method::POST, &at, what).map(drop)
    }

    fn strategy(&self, how: &str) -> Result<&'static str, Error> {
        let known: &[&'static str] = match how {
            "merge" => &["no-ff", "ff"],
            "rebase" => &["rebase-ff-only", "rebase-no-ff", "ff-only"],
            _ => &["squash", "squash-ff-only"],
        };
        let settings = self.rest.get(&self.at("/settings/pull-requests"))?;
        let ways = many(&settings, "/mergeConfig/strategies").iter();
        let ways: Vec<String> = ways
            .filter(|s| got(s, "/enabled") != Value::Bool(false))
            .map(|s| text(s, "/id"))
            .collect();
        let found = known.iter().find(|id| ways.iter().any(|w| w == *id));
        found.copied().ok_or_else(|| {
            Error(format!(
                "This repository does not merge that way. It allows: {}",
                ways.join(", ")
            ))
        })
    }

    fn merge(&self, number: u64, merge: Merge<'_>) -> Result<(), Error> {
        let mut ask = json!({"strategyId": self.strategy(merge.how)?});
        if merge.auto {
            let settings = self.rest.get(&self.at("/settings/auto-merge")).unwrap_or_default();
            if !yes(&settings, "/enabled") {
                return fail("This repository does not wait for the checks. Turn that on in its settings there");
            }
            set(&mut ask, "autoMerge", true);
        }
        let pull = self.raw(number)?;
        self.step(number, "merge", ask)?;
        if !merge.delete || merge.auto {
            return Ok(());
        }
        let from = got(&pull, "/fromRef");
        let [project, name] = ["/repository/project/key", "/repository/slug"].map(|at| escaped(&text(&from, at)));
        let at = format!("/rest/branch-utils/latest/projects/{project}/repos/{name}/branches");
        let ask = json!({"name": got(&from, "/id"), "dryRun": false, "endPoint": got(&from, "/latestCommit")});
        let gone = self.rest.send(Method::DELETE, &at, &ask).map(drop);
        gone.map_err(|e| Error(format!("It is merged, but its branch is still there: {e}")))
    }

    fn review(&self, number: u64, (how, said): (&str, &str), notes: &[Note]) -> Result<(), Error> {
        for note in notes {
            let (kind, side) = match (note.old, note.new) {
                (_, None) => ("REMOVED", "FROM"),
                (None, Some(_)) => ("ADDED", "TO"),
                (Some(_), Some(_)) => ("CONTEXT", "TO"),
            };
            let mut anchor = json!({"path": note.path, "line": note.line(), "lineType": kind, "fileType": side,
                                    "diffType": "EFFECTIVE"});
            if let Some(was) = note.was.as_ref().filter(|w| **w != note.path) {
                set(&mut anchor, "srcPath", was.as_str());
            }
            self.say(number, &json!({"text": note.text, "anchor": anchor}))?;
        }
        if !said.trim().is_empty() {
            self.say(number, &json!({"text": said}))?;
        }
        let status = match how {
            "approve" => "APPROVED",
            "request-changes" => "NEEDS_WORK",
            _ => return Ok(()),
        };
        let Some(me) = self.me() else {
            return fail("The site does not say who this token belongs to");
        };
        let users = format!("/rest/api/latest/users?limit=100&filter={}", escaped(&me));
        let users = self.rest.inside(&users, "/values").unwrap_or_default();
        let own = users.iter().find(|u| text(u, "/name") == me).map(|u| text(u, "/slug"));
        let slug = own.filter(|s| !s.is_empty()).unwrap_or_else(|| me.to_lowercase());
        let at = self.at(&format!("/pull-requests/{number}/participants/{}", escaped(&slug)));
        self.rest.send(Method::PUT, &at, &json!({"status": status})).map(drop)
    }

    fn usual_reviewers(&self, from: &str, to: &str) -> Vec<String> {
        let own = self.rest.get(&self.at("")).unwrap_or_default();
        let id = number(&own, "/id");
        let ends = format!("sourceRefId={}&targetRefId={}", escaped(from), escaped(to));
        let at = format!("/reviewers?sourceRepoId={id}&targetRepoId={id}&{ends}");
        let found = self.rest.list(&self.on("default-reviewers", &at)).unwrap_or_default();
        let me = self.me().unwrap_or_default();
        let names = found.iter().map(|u| text(u, "/name"));
        names.filter(|n| *n != me).collect()
    }
}

impl Forge for DataCenter {
    fn name(&self) -> &'static str {
        "Bitbucket"
    }

    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let of_me = |role: &str| {
            let me = self.me()?;
            Some(format!("state=OPEN&role.1={role}&username.1={}", escaped(&me)))
        };
        let filter = match kind {
            "review" => of_me("REVIEWER"),
            "mine" => of_me("AUTHOR"),
            "merged" => Some("state=MERGED".to_owned()),
            "closed" => Some("state=DECLINED".to_owned()),
            _ => Some("state=OPEN".to_owned()),
        };
        let Some(filter) = filter else {
            return Ok(Vec::new());
        };
        let at = self.at(&format!("/pull-requests?{filter}&order=NEWEST&limit=50"));
        Ok(self.rest.inside(&at, "/values")?.iter().map(shaped).collect())
    }

    fn pull(&self, number: u64) -> Result<Value, Error> {
        let pull = self.raw(number)?;
        let mut out = shaped(&pull);
        let at = format!("/pull-requests/{number}");
        let [page, _, reviews] = talk(&self.all(&format!("{at}/activities"))?);
        set(&mut out, "comments", page);
        set(&mut out, "reviews", reviews);
        let head = text(&pull, "/fromRef/latestCommit");
        let runs = format!("/rest/build-status/latest/commits/{}?limit=100", escaped(&head));
        let runs = self.rest.all(&runs, "/values", NEXT).unwrap_or_default();
        set(
            &mut out,
            "statusCheckRollup",
            runs.iter().map(check).collect::<Vec<_>>(),
        );
        let commits = self.all(&format!("{at}/commits"))?;
        set(
            &mut out,
            "commits",
            commits.iter().rev().map(commit).collect::<Vec<_>>(),
        );
        let size = self.rest.get(&self.at(&format!("{at}/diff-stats-summary/")));
        if let Ok(size) = size {
            set(&mut out, "changedFiles", got(&size, "/filesChanged"));
            set(&mut out, "additions", got(&size, "/totalInsertions"));
            set(&mut out, "deletions", got(&size, "/totalDeletions"));
        }
        if text(&out, "/state") == "OPEN" {
            let tried = self.rest.get(&self.at(&format!("{at}/merge"))).unwrap_or_default();
            let clash = if yes(&tried, "/conflicted") { "CONFLICTING" } else { "" };
            set(&mut out, "mergeable", clash);
        }
        Ok(out)
    }

    fn diff(&self, number: u64) -> Result<String, Error> {
        let at = self.at(&format!("/pull-requests/{number}/diff?contextLines=3"));
        Ok(as_git(&self.rest.plain(&at)?))
    }

    fn remarks(&self, number: u64) -> Result<Vec<Value>, Error> {
        let [_, lines, _] = talk(&self.all(&format!("/pull-requests/{number}/activities"))?);
        Ok(lines)
    }

    fn answer(&self, number: u64, thread: &str, said: &str) -> Result<(), Error> {
        let to: u64 = thread
            .parse()
            .map_err(|_| Error("That conversation is not known".into()))?;
        self.say(number, &json!({"text": said, "parent": {"id": to}}))
    }

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        match step {
            Move::Comment(said) => self.say(number, &json!({"text": said})),
            Move::Review { how, text, notes, .. } => self.review(number, (how, text), notes),
            Move::Merge(merge) => self.merge(number, merge),
            Move::Edit(words) => self.edit(number, words.under("title", "description"), None),
            Move::Base(to) => {
                let to = json!({"toRef": {"id": format!("refs/heads/{to}")}});
                self.edit(number, to, None)
            }
            Move::Ask { add, drop } => {
                let mut names = reviewers(&self.raw(number)?);
                names.retain(|n| !drop.contains(n));
                names.extend(add.iter().cloned());
                self.edit(number, json!({}), Some(&names))
            }
            Move::Ready => self.edit(number, json!({"draft": false}), None),
            Move::Update => {
                let ask = json!({"version": got(&self.raw(number)?, "/version")});
                let at = self.on("git", &format!("/pull-requests/{number}/rebase"));
                self.rest.send(Method::POST, &at, &ask).map(drop)
            }
            Move::Close => self.step(number, "decline", json!({})),
            Move::Reopen => self.step(number, "reopen", json!({})),
            Move::Allow => fail("Bitbucket asks for no such yes"),
        }
    }

    fn propose(&self, branch: &str, title: &str, body: &str) -> Result<String, Error> {
        let base = text(&self.rest.get(&self.at("/default-branch"))?, "/id");
        let from = format!("refs/heads/{branch}");
        let names = self.usual_reviewers(&from, &base);
        let ask = json!({"title": title, "description": body, "fromRef": {"id": from}, "toRef": {"id": base},
                         "reviewers": named(&names)});
        let made = self.rest.send(Method::POST, &self.at("/pull-requests"), &ask)?;
        Ok(text(&made, "/links/self/0/href"))
    }

    fn standing(&self, link: Option<&str>, branch: &str) -> Option<Value> {
        let pull = if let Some(link) = link {
            let link = link.trim_end_matches('/').trim_end_matches("/overview");
            self.raw(number_in(link)?).ok()?
        } else {
            let from = escaped(&format!("refs/heads/{branch}"));
            let at = format!("/pull-requests?state=ALL&direction=OUTGOING&order=NEWEST&limit=20&at={from}");
            let all = self.rest.inside(&self.at(&at), "/values").ok()?;
            all.into_iter().find(|p| text(p, "/fromRef/displayId") == branch)?
        };
        Some(shaped(&pull))
    }

    fn head_of(&self, _: u64, branch: &str) -> String {
        format!("refs/heads/{branch}")
    }

    fn check_out(&self, at: &Path, number: u64, branch: &str) -> Result<(), Error> {
        let pull = self.raw(number)?;
        let from = self.head_of(number, branch);
        if !yes(&shaped(&pull), "/isCrossRepository") {
            return git::take(at, &from, branch);
        }
        let own = git::remote(&self.dir).unwrap_or_default();
        let ssh = !own.starts_with("http");
        let ways = many(&pull, "/fromRef/repository/links/clone").iter();
        let mut ways = ways.filter(|w| (text(w, "/name") == "ssh") == ssh);
        let Some(copy) = ways.next().map(|w| text(w, "/href")) else {
            return fail("The site does not say where the other copy of this repository is");
        };
        git::take_from(at, &copy, &from, branch)
    }

    fn can(&self) -> &'static [Can] {
        &[
            Can::Ask,
            Can::Base,
            Can::Ready,
            Can::Update,
            Can::Close,
            Can::Reopen,
            Can::Wait,
            Can::Drop,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_git_address_names_its_project_and_repository() {
        assert_eq!(path("scm/TEAM/app"), "projects/TEAM/repos/app");
        assert_eq!(path("team/app"), "projects/team/repos/app");
        assert_eq!(path("~sam/app"), "projects/~sam/repos/app");
    }

    #[test]
    fn only_the_heads_of_a_patch_get_the_names_of_git() {
        let patch =
            "diff --git src://a.txt dst://a.txt\n--- src://a.txt\n+++ dst://a.txt\n@@ -1,2 +1 @@\n--- src://x\n y\n";
        let wanted = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1 @@\n--- src://x\n y\n";
        assert_eq!(as_git(patch), wanted);
    }

    #[test]
    fn a_verdict_that_was_taken_back_is_not_shown() {
        let one = |what: &str, who: &str| json!({"action": what, "user": {"name": who}});
        let happened = [one("UNAPPROVED", "kim"), one("APPROVED", "kim"), one("REVIEWED", "lee")];
        let [_, _, reviews] = talk(&happened);
        assert_eq!(reviews.len(), 1);
        assert_eq!(text(&reviews[0], "/author/login"), "lee");
    }
}
