use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::rest::Rest;
use super::{Forge, Merge, Move, Note, Step, Ways, got, many, number, number_in, set, text, yes};
use crate::{Error, fail};

/// A project on GitLab.
pub struct Gitlab {
    rest: Rest,
    at: String,
}

fn people(from: &Value, at: &str) -> Vec<Value> {
    let all = many(from, at).iter();
    all.map(|p| json!({"login": got(p, "/username")})).collect()
}

fn state(from: &Value) -> &'static str {
    match text(from, "/state").as_str() {
        "merged" => "MERGED",
        "closed" | "locked" => "CLOSED",
        _ => "OPEN",
    }
}

fn checked(status: &str) -> &'static str {
    match status {
        "success" | "skipped" | "manual" => "SUCCESS",
        "failed" | "canceled" => "FAILURE",
        _ => "PENDING",
    }
}

fn shaped(from: &Value) -> Value {
    let names = many(from, "/labels").iter();
    let labels: Vec<Value> = names.map(|name| json!({"name": name})).collect();
    let conflicts = if yes(from, "/has_conflicts") { "CONFLICTING" } else { "" };
    json!({
        "number": got(from, "/iid"), "title": got(from, "/title"), "body": got(from, "/description"), "state": state(from),
        "isDraft": yes(from, "/draft"), "headRefName": got(from, "/source_branch"), "baseRefName": got(from, "/target_branch"),
        "updatedAt": got(from, "/updated_at"), "createdAt": got(from, "/created_at"), "url": got(from, "/web_url"), "labels": labels,
        "author": {"login": got(from, "/author/username")}, "headRefOid": got(from, "/sha"), "mergeable": conflicts,
        "reviewRequests": people(from, "/reviewers"), "assignees": people(from, "/assignees"),
        "isCrossRepository": got(from, "/source_project_id") != got(from, "/target_project_id"),
    })
}

fn notes(from: &[Value]) -> Vec<Value> {
    let said = from
        .iter()
        .filter(|n| !yes(n, "/system") && text(n, "/type") != "DiffNote");
    said.map(|n| json!({"author": {"login": got(n, "/author/username")}, "body": got(n, "/body"), "createdAt": got(n, "/created_at")}))
        .collect()
}

fn remark(thread: &Value, from: &Value) -> Option<Value> {
    let place = from.pointer("/position").filter(|p| !p.is_null())?;
    let new = got(place, "/new_line");
    let old = new.is_null();
    let (path, line) = if old {
        (got(place, "/old_path"), got(place, "/old_line"))
    } else {
        (got(place, "/new_path"), new)
    };
    Some(
        json!({"path": path, "line": line, "old": old, "thread": got(thread, "/id"), "body": got(from, "/body"),
               "author": {"login": got(from, "/author/username")}, "createdAt": got(from, "/created_at")}),
    )
}

impl Gitlab {
    pub fn new(rest: Rest, repo: &str) -> Self {
        let at = format!("/api/v4/projects/{}", escaped(repo));
        Self { rest, at }
    }

    fn mr(&self, number: u64) -> String {
        format!("{}/merge_requests/{number}", self.at)
    }

    fn me(&self) -> Result<u64, Error> {
        Ok(number(&self.rest.get("/api/v4/user")?, "/id"))
    }

    fn jobs(&self, pull: &Value) -> Vec<Value> {
        let pipeline = number(pull, "/head_pipeline/id");
        if pipeline == 0 {
            return Vec::new();
        }
        let path = format!("{}/pipelines/{pipeline}/jobs?per_page=100", self.at);
        let job = |j: &Value| {
            let state = if yes(j, "/allow_failure") && text(j, "/status") == "failed" {
                "NEUTRAL"
            } else {
                checked(&text(j, "/status"))
            };
            json!({"name": got(j, "/name"), "state": state, "workflowName": got(j, "/stage"), "detailsUrl": got(j, "/web_url")})
        };
        self.rest.list(&path).unwrap_or_default().iter().map(job).collect()
    }

    fn approvals(&self, number: u64) -> Vec<Value> {
        let found = self
            .rest
            .get(&format!("{}/approvals", self.mr(number)))
            .unwrap_or_default();
        let by = many(&found, "/approved_by").iter();
        by.map(|a| json!({"state": "APPROVED", "author": {"login": got(a, "/user/username")}, "submittedAt": got(a, "/approved_at")}))
            .collect()
    }

    fn merge(&self, number: u64, merge: Merge<'_>) -> Result<(), Error> {
        let mut ask = json!({
            "squash": merge.how == "squash", "should_remove_source_branch": merge.delete,
            "auto_merge": merge.auto, "merge_when_pipeline_succeeds": merge.auto,
        });
        if let Some(head) = merge.head {
            set(&mut ask, "sha", head);
        }
        self.rest
            .send(Method::PUT, &format!("{}/merge", self.mr(number)), &ask)
            .map(drop)
    }

    fn leave(&self, number: u64, notes: &[Note]) -> Result<(), Error> {
        let at = format!("{}/draft_notes", self.mr(number));
        let refs = got(&self.rest.get(&self.mr(number))?, "/diff_refs");
        let mut made = Vec::new();
        let place = |n: &Note| {
            json!({"position_type": "text", "base_sha": got(&refs, "/base_sha"), "start_sha": got(&refs, "/start_sha"),
                   "head_sha": got(&refs, "/head_sha"), "new_path": n.path, "old_path": n.was.as_ref().unwrap_or(&n.path),
                   "new_line": n.new, "old_line": n.old})
        };
        let put = notes.iter().try_for_each(|n| {
            let ask = json!({"note": n.text, "position": place(n)});
            made.push(super::number(&self.rest.send(Method::POST, &at, &ask)?, "/id"));
            Ok(())
        });
        let shown = put.and_then(|()| self.rest.send(Method::POST, &format!("{at}/bulk_publish"), &json!({})));
        if shown.is_err() {
            for id in made {
                self.rest.text(Method::DELETE, &format!("{at}/{id}"), None).ok();
            }
        }
        shown.map(drop)
    }

    fn put(&self, number: u64, ask: &Value) -> Result<(), Error> {
        self.rest.send(Method::PUT, &self.mr(number), ask).map(drop)
    }

    fn ask(&self, number: u64, add: &[String], drop: &[String]) -> Result<(), Error> {
        let now = self.rest.get(&self.mr(number))?;
        let now = many(&now, "/reviewers").iter();
        let mut ids: Vec<u64> = now
            .filter(|r| !drop.contains(&text(r, "/username")))
            .map(|r| super::number(r, "/id"))
            .collect();
        for name in add {
            let found = self.rest.list(&format!("/api/v4/users?username={}", escaped(name)))?;
            let Some(person) = found.first() else {
                return fail(format!("GitLab knows nobody called {name}"));
            };
            ids.push(super::number(person, "/id"));
        }
        self.put(number, &json!({"reviewer_ids": ids}))
    }

    fn undraft(&self, number: u64) -> Result<(), Error> {
        let title = text(&self.rest.get(&self.mr(number))?, "/title");
        let marks = ["Draft:", "[Draft]", "(Draft)"];
        let title = marks
            .iter()
            .fold(title.as_str(), |t, m| t.strip_prefix(m).unwrap_or(t).trim_start());
        self.put(number, &json!({"title": title}))
    }
}

impl Forge for Gitlab {
    fn name(&self) -> &'static str {
        "GitLab"
    }

    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let filter = match kind {
            "review" | "mine" if !self.rest.signed() => return Ok(Vec::new()),
            "review" => format!("state=opened&reviewer_id={}", self.me()?),
            "mine" => format!("state=opened&author_id={}", self.me()?),
            "merged" | "closed" => format!("state={kind}"),
            _ => "state=opened".to_owned(),
        };
        let path = format!("{}/merge_requests?per_page=50&order_by=updated_at&{filter}", self.at);
        Ok(self.rest.list(&path)?.iter().map(shaped).collect())
    }

    fn pull(&self, number: u64) -> Result<Value, Error> {
        let at = self.mr(number);
        let pull = self.rest.get(&at)?;
        let mut out = shaped(&pull);
        let reviews = self.approvals(number);
        if !reviews.is_empty() {
            set(&mut out, "reviewDecision", "APPROVED");
        }
        set(&mut out, "reviews", reviews);
        set(&mut out, "statusCheckRollup", self.jobs(&pull));
        let said = self.rest.list(&format!("{at}/notes?sort=asc&per_page=100"))?;
        set(&mut out, "comments", notes(&said));
        let commit = |c: &Value| {
            json!({"oid": got(c, "/id"), "messageHeadline": got(c, "/title"), "committedDate": got(c, "/committed_date"),
                   "authors": [{"login": got(c, "/author_name")}]})
        };
        let commits = self.rest.list(&format!("{at}/commits?per_page=100"))?;
        set(
            &mut out,
            "commits",
            commits.iter().rev().map(commit).collect::<Vec<Value>>(),
        );
        set(
            &mut out,
            "changedFiles",
            text(&pull, "/changes_count")
                .trim_end_matches('+')
                .parse()
                .unwrap_or(0_u64),
        );
        Ok(out)
    }

    fn diff(&self, number: u64) -> Result<String, Error> {
        self.rest
            .text(Method::GET, &format!("{}/raw_diffs", self.mr(number)), None)
    }

    fn remarks(&self, number: u64) -> Result<Vec<Value>, Error> {
        let all = self
            .rest
            .list(&format!("{}/discussions?per_page=100", self.mr(number)))?;
        let said = all
            .iter()
            .flat_map(|d| many(d, "/notes").iter().filter_map(move |n| remark(d, n)));
        Ok(said.collect())
    }

    fn answer(&self, number: u64, thread: &str, text: &str) -> Result<(), Error> {
        let at = format!("{}/discussions/{}/notes", self.mr(number), escaped(thread));
        self.rest.send(Method::POST, &at, &json!({"body": text})).map(drop)
    }

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        let at = self.mr(number);
        if let Move::Review { how, text, notes, head } = step
            && !notes.is_empty()
        {
            self.leave(number, notes)?;
            if how == "comment" && text.is_empty() {
                return Ok(());
            }
            let notes = &[];
            return self.change(number, Move::Review { how, text, notes, head });
        }
        let note = |said: &str| {
            self.rest
                .send(Method::POST, &format!("{at}/notes"), &json!({"body": said}))
                .map(drop)
        };
        match step {
            Move::Review {
                how: "approve",
                text: said,
                head,
                ..
            } => {
                let ask = head.map_or_else(|| json!({}), |sha| json!({"sha": sha}));
                self.rest.send(Method::POST, &format!("{at}/approve"), &ask)?;
                if said.is_empty() { Ok(()) } else { note(said) }
            }
            Move::Comment(said)
            | Move::Review {
                how: "comment",
                text: said,
                ..
            } => note(said),
            Move::Review { .. } => fail("GitLab has no such verdict"),
            Move::Merge(merge) => self.merge(number, merge),
            Move::Ready => self.undraft(number),
            Move::Update => self
                .rest
                .send(Method::PUT, &format!("{at}/rebase"), &json!({}))
                .map(drop),
            Move::Edit(words) => self.put(number, &words.under("title", "description")),
            Move::Base(to) => self.put(number, &json!({"target_branch": to})),
            Move::Ask { add, drop } => self.ask(number, add, drop),
            Move::Allow => fail("GitLab asks for no such yes"),
            Move::Close => self.put(number, &json!({"state_event": "close"})),
            Move::Reopen => self.put(number, &json!({"state_event": "reopen"})),
        }
    }

    fn propose(&self, branch: &str, title: &str, body: &str) -> Result<String, Error> {
        let base = text(&self.rest.get(&self.at)?, "/default_branch");
        let ask = json!({"source_branch": branch, "target_branch": base, "title": title, "description": body});
        let made = self
            .rest
            .send(Method::POST, &format!("{}/merge_requests", self.at), &ask)?;
        Ok(text(&made, "/web_url"))
    }

    fn standing(&self, link: Option<&str>, branch: &str) -> Option<Value> {
        let pull = if let Some(link) = link {
            self.rest.get(&self.mr(number_in(link)?)).ok()?
        } else {
            let path = format!(
                "{}/merge_requests?per_page=1&source_branch={}",
                self.at,
                escaped(branch)
            );
            self.rest.list(&path).ok()?.into_iter().next()?
        };
        Some(shaped(&pull))
    }

    fn head_of(&self, number: u64, _: &str) -> String {
        format!("refs/merge-requests/{number}/head")
    }

    fn issues(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let filter = match kind {
            "assigned" | "mine" if !self.rest.signed() => return Ok(Vec::new()),
            "assigned" => "state=opened&scope=assigned_to_me",
            "mine" => "state=opened&scope=created_by_me",
            "closed" => "state=closed",
            _ => "state=opened",
        };
        let path = format!("{}/issues?per_page=50&order_by=updated_at&{filter}", self.at);
        Ok(self.rest.list(&path)?.iter().map(shaped).collect())
    }

    fn issue(&self, number: u64) -> Result<Value, Error> {
        let at = format!("{}/issues/{number}", self.at);
        let mut out = shaped(&self.rest.get(&at)?);
        set(
            &mut out,
            "comments",
            notes(&self.rest.list(&format!("{at}/notes?sort=asc&per_page=100"))?),
        );
        Ok(out)
    }

    fn report(&self, title: &str, body: &str) -> Result<u64, Error> {
        let ask = json!({"title": title, "description": body});
        let made = self.rest.send(Method::POST, &format!("{}/issues", self.at), &ask)?;
        Ok(number(&made, "/iid"))
    }

    fn tend(&self, number: u64, step: Step<'_>) -> Result<(), Error> {
        let at = format!("{}/issues/{number}", self.at);
        let event = match step {
            Step::Comment(said) => {
                let note = json!({"body": said});
                return self.rest.send(Method::POST, &format!("{at}/notes"), &note).map(drop);
            }
            Step::Edit(words) => {
                let ask = words.under("title", "description");
                return self.rest.send(Method::PUT, &at, &ask).map(drop);
            }
            Step::Close => "close",
            Step::Reopen => "reopen",
        };
        self.rest
            .send(Method::PUT, &at, &json!({"state_event": event}))
            .map(drop)
    }

    fn ways(&self) -> Ways {
        &[
            ("merge", "As the project is set up"),
            ("squash", "Squash into one commit"),
        ]
    }

    fn verdicts(&self) -> Ways {
        &[("approve", "Approve"), ("comment", "Comment")]
    }
}
