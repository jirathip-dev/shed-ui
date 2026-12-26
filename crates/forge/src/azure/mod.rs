mod place;
mod work;

use std::path::{Path, PathBuf};

use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

pub use place::usual;

use super::rest::Rest;
use super::{Can, Forge, Merge, Move, Note, Step, Ways, got, many, number, number_in, set, text, yes};
use crate::{Error, fail, git};

const VERSION: &str = "api-version=7.1";
const PREVIEW: &str = "api-version=7.1-preview.1";

/// A repository on Azure DevOps.
pub struct Azure {
    rest: Rest,
    dir: PathBuf,
    home: String,
    project: String,
    repo: String,
}

fn who(from: &Value) -> Value {
    json!({"login": got(from, "/displayName")})
}

fn branch(from: &Value, at: &str) -> String {
    text(from, at).trim_start_matches("refs/heads/").to_owned()
}

fn state(from: &Value) -> &'static str {
    match text(from, "/status").as_str() {
        "completed" => "MERGED",
        "abandoned" => "CLOSED",
        _ => "OPEN",
    }
}

fn verdict(from: &Value) -> Option<Value> {
    let state = match from.pointer("/vote").and_then(Value::as_i64)? {
        5.. => "APPROVED",
        ..=-1 => "CHANGES_REQUESTED",
        _ => return None,
    };
    Some(json!({"state": state, "author": who(from)}))
}

fn policy(from: &Value) -> Option<Value> {
    let state = match text(from, "/status").as_str() {
        "approved" => "SUCCESS",
        "queued" | "running" => "PENDING",
        "notApplicable" => return None,
        _ => "FAILURE",
    };
    let names = ["/configuration/settings/displayName", "/configuration/type/displayName"].map(|at| text(from, at));
    let name = names.into_iter().find(|n| !n.is_empty())?;
    let state = if yes(from, "/configuration/isBlocking") || state != "FAILURE" {
        state
    } else {
        "NEUTRAL"
    };
    Some(json!({"name": name, "state": state, "workflowName": "Policy"}))
}

fn status(from: &Value) -> Value {
    let state = match text(from, "/state").as_str() {
        "succeeded" | "notApplicable" => "SUCCESS",
        "pending" | "notSet" => "PENDING",
        _ => "FAILURE",
    };
    json!({"name": got(from, "/context/name"), "state": state, "workflowName": got(from, "/description"),
           "detailsUrl": got(from, "/targetUrl")})
}

fn latest(all: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for one in all.iter().map(status) {
        out.retain(|o| got(o, "/name") != got(&one, "/name"));
        out.push(one);
    }
    out
}

fn said(from: &Value) -> Value {
    json!({"author": who(&got(from, "/author")), "body": got(from, "/content"), "createdAt": got(from, "/publishedDate")})
}

fn spoken(thread: &Value) -> impl Iterator<Item = &Value> {
    let gone = yes(thread, "/isDeleted");
    let all = many(thread, "/comments").iter();
    all.filter(move |c| !gone && !yes(c, "/isDeleted") && text(c, "/commentType") != "system")
}

fn remarks_of(thread: &Value) -> Vec<Value> {
    let place = got(thread, "/threadContext");
    let new = got(&place, "/rightFileStart/line");
    let old = new.is_null();
    let line = if old { got(&place, "/leftFileStart/line") } else { new };
    let path = text(&place, "/filePath").trim_start_matches('/').to_owned();
    let shape = |c: &Value| {
        let mut out = said(c);
        set(&mut out, "path", path.as_str());
        set(&mut out, "line", line.clone());
        set(&mut out, "old", old);
        set(&mut out, "thread", number(thread, "/id").to_string());
        out
    };
    let on_line = !path.is_empty() && !line.is_null();
    spoken(thread).filter(|_| on_line).map(shape).collect()
}

fn note_at(note: &Note) -> Value {
    let side = if note.new.is_some() { "right" } else { "left" };
    let path = note.was.as_ref().filter(|_| note.new.is_none()).unwrap_or(&note.path);
    let mut place = json!({"filePath": format!("/{path}")});
    for end in ["Start", "End"] {
        let key = format!("{side}File{end}");
        set(&mut place, &key, json!({"line": note.line(), "offset": 1}));
    }
    json!({"comments": [{"parentCommentId": 0, "content": note.text, "commentType": 1}], "status": 1, "threadContext": place})
}

impl Azure {
    pub fn new(rest: Rest, dir: &Path, repo: &str) -> Option<Self> {
        let (front, repo) = repo
            .split_once("/_git/")
            .or_else(|| Some(("", repo.strip_prefix("_git/")?)))?;
        let (home, project) = front.rsplit_once('/').unwrap_or(("", front));
        let slash = |part: &str| {
            let words: Vec<String> = part.split('/').map(escaped).collect();
            let path = words.join("/");
            if path.is_empty() { path } else { format!("/{path}") }
        };
        let project = if project.is_empty() { repo } else { project };
        Some(Self {
            rest,
            dir: dir.to_owned(),
            home: slash(home),
            project: slash(project),
            repo: escaped(repo),
        })
    }

    fn at(&self, rest: &str) -> String {
        let (home, project, repo) = (&self.home, &self.project, &self.repo);
        format!("{home}{project}/_apis/git/repositories/{repo}{rest}")
    }

    fn pr(&self, number: u64, rest: &str) -> String {
        let mark = if rest.contains('?') { '&' } else { '?' };
        self.at(&format!("/pullRequests/{number}{rest}{mark}{VERSION}"))
    }

    fn values(&self, path: &str) -> Result<Vec<Value>, Error> {
        self.rest.inside(path, "/value")
    }

    fn me(&self) -> Result<String, Error> {
        let path = format!("{}/_apis/connectionData?{PREVIEW}", self.home);
        Ok(text(&self.rest.get(&path)?, "/authenticatedUser/id"))
    }

    fn shaped(&self, from: &Value) -> Value {
        let id = number(from, "/pullRequestId");
        let (home, project, repo) = (&self.home, &self.project, &self.repo);
        let url = format!("{}{home}{project}/_git/{repo}/pullrequest/{id}", self.rest.web);
        let ended = got(from, "/closedDate");
        let updated = if ended.is_null() {
            got(from, "/creationDate")
        } else {
            ended
        };
        let clash = text(from, "/mergeStatus") == "conflicts";
        json!({
            "number": id, "title": got(from, "/title"), "body": got(from, "/description"), "state": state(from),
            "isDraft": yes(from, "/isDraft"), "headRefName": branch(from, "/sourceRefName"),
            "baseRefName": branch(from, "/targetRefName"), "createdAt": got(from, "/creationDate"), "updatedAt": updated,
            "headRefOid": got(from, "/lastMergeSourceCommit/commitId"), "url": url, "author": who(&got(from, "/createdBy")), "labels": got(from, "/labels"),
            "mergeable": if clash { "CONFLICTING" } else { "" },
            "isCrossRepository": from.pointer("/forkSource").is_some_and(Value::is_object),
            "reviewRequests": many(from, "/reviewers").iter().filter(|r| number(r, "/vote") == 0 && verdict(r).is_none())
                .map(who).collect::<Vec<Value>>(),
        })
    }

    fn checks(&self, pull: &Value) -> Vec<Value> {
        let id = number(pull, "/pullRequestId");
        let whose = text(pull, "/repository/project/id");
        let about = escaped(&format!("vstfs:///CodeReview/CodeReviewId/{whose}/{id}"));
        let path = format!(
            "{}{}/_apis/policy/evaluations?artifactId={about}&{PREVIEW}",
            self.home, self.project
        );
        let rules = self.values(&path).unwrap_or_default();
        let told = self.values(&self.pr(id, "/statuses")).unwrap_or_default();
        let mut out: Vec<Value> = rules.iter().filter_map(policy).collect();
        out.extend(latest(&told));
        out
    }

    fn patch(&self, number: u64, ask: &Value) -> Result<(), Error> {
        self.rest.send(Method::PATCH, &self.pr(number, ""), ask).map(drop)
    }

    fn thread(&self, number: u64, ask: &Value) -> Result<(), Error> {
        self.rest
            .send(Method::POST, &self.pr(number, "/threads"), ask)
            .map(drop)
    }

    fn say(&self, number: u64, said: &str) -> Result<(), Error> {
        let comment = json!({"parentCommentId": 0, "content": said, "commentType": 1});
        self.thread(number, &json!({"comments": [comment]}))
    }

    fn review(&self, number: u64, how: &str, said: &str, notes: &[Note]) -> Result<(), Error> {
        notes.iter().try_for_each(|n| self.thread(number, &note_at(n)))?;
        let vote = match how {
            "approve" => 10,
            "request-changes" => -5,
            _ => 0,
        };
        if vote != 0 {
            let at = self.pr(number, &format!("/reviewers/{}", escaped(&self.me()?)));
            self.rest.send(Method::PUT, &at, &json!({"vote": vote}))?;
        }
        if said.is_empty() {
            return Ok(());
        }
        self.say(number, said)
    }

    fn merge(&self, number: u64, merge: Merge<'_>) -> Result<(), Error> {
        let how = match merge.how {
            "squash" => "squash",
            "rebase" => "rebase",
            _ => "noFastForward",
        };
        let options = json!({"mergeStrategy": how, "deleteSourceBranch": merge.delete});
        if merge.auto {
            let ask = json!({"autoCompleteSetBy": {"id": self.me()?}, "completionOptions": options});
            return self.patch(number, &ask);
        }
        let head = match merge.head {
            Some(id) => json!({"commitId": id}),
            None => got(&self.rest.get(&self.pr(number, ""))?, "/lastMergeSourceCommit"),
        };
        let ask = json!({"status": "completed", "lastMergeSourceCommit": head, "completionOptions": options});
        self.patch(number, &ask)
    }
}

impl Forge for Azure {
    fn name(&self) -> &'static str {
        "Azure DevOps"
    }

    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let of_me = |role: &str| Ok::<_, Error>(format!("active&searchCriteria.{role}={}", escaped(&self.me()?)));
        let filter = match kind {
            "review" | "mine" if !self.rest.signed() => return Ok(Vec::new()),
            "review" => of_me("reviewerId")?,
            "mine" => of_me("creatorId")?,
            "merged" => "completed".to_owned(),
            "closed" => "abandoned".to_owned(),
            _ => "active".to_owned(),
        };
        let path = self.at(&format!(
            "/pullrequests?$top=50&searchCriteria.status={filter}&{VERSION}"
        ));
        Ok(self.values(&path)?.iter().map(|p| self.shaped(p)).collect())
    }

    fn pull(&self, number: u64) -> Result<Value, Error> {
        let pull = self.rest.get(&self.pr(number, ""))?;
        let mut out = self.shaped(&pull);
        let reviews: Vec<Value> = many(&pull, "/reviewers").iter().filter_map(verdict).collect();
        set(&mut out, "reviewDecision", super::decision(&reviews));
        set(&mut out, "reviews", reviews);
        set(&mut out, "statusCheckRollup", self.checks(&pull));
        let threads = self.values(&self.pr(number, "/threads"))?;
        let talk = threads.iter().filter(|t| remarks_of(t).is_empty()).flat_map(spoken);
        set(&mut out, "comments", talk.map(said).collect::<Vec<Value>>());
        let commit = |c: &Value| {
            json!({"oid": got(c, "/commitId"), "messageHeadline": text(c, "/comment").lines().next().unwrap_or_default(),
                   "committedDate": got(c, "/author/date"), "authors": [{"login": got(c, "/author/name")}]})
        };
        let commits = self.values(&self.pr(number, "/commits?$top=100"))?;
        set(
            &mut out,
            "commits",
            commits.iter().rev().map(commit).collect::<Vec<Value>>(),
        );
        let rounds = self.values(&self.pr(number, "/iterations")).unwrap_or_default();
        if let Some(last) = rounds.last() {
            let path = self.pr(number, &format!("/iterations/{}/changes", super::number(last, "/id")));
            let changes = self.rest.inside(&path, "/changeEntries").unwrap_or_default();
            let files = changes.iter().filter(|c| !yes(c, "/item/isFolder"));
            set(&mut out, "changedFiles", files.count());
        }
        Ok(out)
    }

    fn diff(&self, number: u64) -> Result<String, Error> {
        let pull = self.rest.get(&self.pr(number, ""))?;
        let ends = ["/lastMergeTargetCommit/commitId", "/lastMergeSourceCommit/commitId"].map(|at| text(&pull, at));
        let refs = ["/targetRefName", "/sourceRefName"].map(|at| text(&pull, at));
        git::between(&self.dir, &ends, &refs)
    }

    fn remarks(&self, number: u64) -> Result<Vec<Value>, Error> {
        let threads = self.values(&self.pr(number, "/threads"))?;
        Ok(threads.iter().flat_map(remarks_of).collect())
    }

    fn answer(&self, number: u64, thread: &str, text: &str) -> Result<(), Error> {
        let at = self.pr(number, &format!("/threads/{}/comments", escaped(thread)));
        let ask = json!({"parentCommentId": 1, "content": text, "commentType": 1});
        self.rest.send(Method::POST, &at, &ask).map(drop)
    }

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        match step {
            Move::Comment(said) => self.say(number, said),
            Move::Review { how, text, notes, .. } => self.review(number, how, text, notes),
            Move::Merge(merge) => self.merge(number, merge),
            Move::Edit(words) => self.patch(number, &words.under("title", "description")),
            Move::Base(to) => self.patch(number, &json!({"targetRefName": format!("refs/heads/{to}")})),
            Move::Ask { .. } => fail("Ask for a review on Azure DevOps itself"),
            Move::Allow => fail("Azure DevOps asks for no such yes"),
            Move::Ready => self.patch(number, &json!({"isDraft": false})),
            Move::Close => self.patch(number, &json!({"status": "abandoned"})),
            Move::Reopen => self.patch(number, &json!({"status": "active"})),
            Move::Update => fail("Azure DevOps does not update a branch. Ask the thread to do it"),
        }
    }

    fn propose(&self, branch: &str, title: &str, body: &str) -> Result<String, Error> {
        let base = got(&self.rest.get(&self.at(&format!("?{VERSION}")))?, "/defaultBranch");
        let ask = json!({"sourceRefName": format!("refs/heads/{branch}"), "targetRefName": base, "title": title,
                         "description": body});
        let path = self.at(&format!("/pullrequests?{VERSION}"));
        Ok(text(&self.shaped(&self.rest.send(Method::POST, &path, &ask)?), "/url"))
    }

    fn standing(&self, link: Option<&str>, branch: &str) -> Option<Value> {
        let pull = if let Some(link) = link {
            self.rest.get(&self.pr(number_in(link)?, "")).ok()?
        } else {
            let from = escaped(&format!("refs/heads/{branch}"));
            let filter = format!("searchCriteria.status=all&searchCriteria.sourceRefName={from}");
            let path = self.at(&format!("/pullrequests?$top=1&{filter}&{VERSION}"));
            self.values(&path).ok()?.into_iter().next()?
        };
        Some(self.shaped(&pull))
    }

    fn head_of(&self, _: u64, branch: &str) -> String {
        format!("refs/heads/{branch}")
    }

    fn issues(&self, kind: &str) -> Result<Vec<Value>, Error> {
        self.work_items(kind)
    }

    fn issue(&self, number: u64) -> Result<Value, Error> {
        self.work_item(number)
    }

    fn report(&self, title: &str, body: &str) -> Result<u64, Error> {
        self.new_work_item(title, body)
    }

    fn tend(&self, number: u64, step: Step<'_>) -> Result<(), Error> {
        self.tend_work_item(number, step)
    }

    fn ways(&self) -> Ways {
        super::WAYS
    }

    fn can(&self) -> &'static [Can] {
        &[Can::Base, Can::Ready, Can::Close, Can::Reopen, Can::Wait, Can::Drop]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vote_and_a_policy_say_what_they_mean() {
        let vote = |n: i64| verdict(&json!({"vote": n, "displayName": "Kim"})).map(|v| text(&v, "/state"));
        assert_eq!(
            [vote(10), vote(-10), vote(0)],
            [Some("APPROVED".into()), Some("CHANGES_REQUESTED".into()), None]
        );
        let rule = |status: &str, must: bool| {
            let rule =
                json!({"status": status, "configuration": {"isBlocking": must, "type": {"displayName": "Build"}}});
            policy(&rule).map(|p| text(&p, "/state"))
        };
        assert_eq!(rule("rejected", true).as_deref(), Some("FAILURE"));
        assert_eq!(rule("rejected", false).as_deref(), Some("NEUTRAL"));
        assert_eq!(rule("notApplicable", true), None);
    }

    #[test]
    fn only_the_newest_status_of_a_check_counts() {
        let one = |state: &str| json!({"context": {"name": "ci"}, "state": state});
        let all = latest(&[one("pending"), one("succeeded")]);
        assert_eq!(all.iter().map(|s| text(s, "/state")).collect::<Vec<_>>(), ["SUCCESS"]);
    }

    #[test]
    fn a_note_on_a_removed_line_goes_to_the_left() {
        let note = Note {
            path: "new.rs".into(),
            was: Some("old.rs".into()),
            old: Some(4),
            ..Note::default()
        };
        let place = got(&note_at(&note), "/threadContext");
        assert_eq!(
            place,
            json!({"filePath": "/old.rs", "leftFileStart": {"line": 4, "offset": 1}, "leftFileEnd": {"line": 4, "offset": 1}})
        );
    }
}
