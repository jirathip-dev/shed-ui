use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::rest::Rest;
use super::{Forge, Merge, Move, Note, Step, got, many, number, number_in, set, text, with, yes};
use crate::{Error, fail};

/// A repository on Forgejo or Gitea.
pub struct Gitea {
    pub rest: Rest,
    pub repo: String,
}

fn login(from: &Value) -> Value {
    json!({"login": got(from, "/login")})
}

fn people(from: &Value, at: &str) -> Vec<Value> {
    many(from, at).iter().map(login).collect()
}

fn shaped(from: &Value) -> Value {
    let state = if yes(from, "/merged") {
        "MERGED"
    } else if text(from, "/state") == "closed" {
        "CLOSED"
    } else {
        "OPEN"
    };
    let clash = state == "OPEN" && got(from, "/mergeable") == Value::Bool(false);
    json!({
        "number": got(from, "/number"), "title": got(from, "/title"), "body": got(from, "/body"), "state": state,
        "isDraft": yes(from, "/draft"), "headRefName": got(from, "/head/ref"), "baseRefName": got(from, "/base/ref"),
        "headRefOid": got(from, "/head/sha"), "isCrossRepository": got(from, "/head/repo/id") != got(from, "/base/repo/id"),
        "updatedAt": got(from, "/updated_at"), "createdAt": got(from, "/created_at"), "url": got(from, "/html_url"),
        "author": login(&got(from, "/user")), "labels": got(from, "/labels"), "additions": got(from, "/additions"),
        "deletions": got(from, "/deletions"), "changedFiles": got(from, "/changed_files"),
        "mergeable": if clash { "CONFLICTING" } else { "" },
        "reviewRequests": people(from, "/requested_reviewers"), "assignees": people(from, "/assignees"),
    })
}

fn notes(from: &[Value]) -> Vec<Value> {
    let note = |n: &Value| json!({"author": login(&got(n, "/user")), "body": got(n, "/body"), "createdAt": got(n, "/created_at")});
    from.iter().map(note).collect()
}

fn reviews(from: &[Value]) -> Vec<Value> {
    let review = |r: &Value| {
        let state = match text(r, "/state").as_str() {
            "APPROVED" => "APPROVED",
            "REQUEST_CHANGES" => "CHANGES_REQUESTED",
            "COMMENT" => "COMMENTED",
            _ => return None,
        };
        let old = yes(r, "/dismissed") || yes(r, "/stale");
        Some(
            json!({"author": login(&got(r, "/user")), "body": got(r, "/body"), "submittedAt": got(r, "/submitted_at"),
                    "state": if old { "COMMENTED" } else { state }}),
        )
    };
    from.iter().filter_map(review).collect()
}

fn remark(from: &Value) -> Value {
    let new = number(from, "/position");
    let (line, old) = if new > 0 {
        (new, false)
    } else {
        (number(from, "/original_position"), true)
    };
    json!({"path": got(from, "/path"), "line": line, "old": old, "author": login(&got(from, "/user")),
           "body": got(from, "/body"), "createdAt": got(from, "/created_at")})
}

impl Gitea {
    fn at(&self, rest: &str) -> String {
        let repo: Vec<String> = self.repo.split('/').map(escaped).collect();
        format!("/api/v1/repos/{}/{rest}", repo.join("/"))
    }

    fn me(&self) -> Result<String, Error> {
        Ok(text(&self.rest.get("/api/v1/user")?, "/login"))
    }

    fn checks(&self, sha: &str) -> Vec<Value> {
        let path = self.at(&format!("commits/{}/status", escaped(sha)));
        let found = self.rest.get(&path).unwrap_or_default();
        let check = |c: &Value| {
            let state = match text(c, "/status").as_str() {
                "success" | "warning" | "skipped" => "SUCCESS",
                "pending" => "PENDING",
                _ => "FAILURE",
            };
            json!({"name": got(c, "/context"), "state": state, "workflowName": got(c, "/description"), "detailsUrl": got(c, "/target_url")})
        };
        many(&found, "/statuses").iter().map(check).collect()
    }

    fn merge(&self, number: u64, merge: Merge<'_>) -> Result<(), Error> {
        let mut ask = json!({"Do": merge.how, "delete_branch_after_merge": merge.delete,
                         "merge_when_checks_succeed": merge.auto});
        if let Some(head) = merge.head {
            set(&mut ask, "head_commit_id", head);
        }
        self.rest
            .send(Method::POST, &self.at(&format!("pulls/{number}/merge")), &ask)
            .map(drop)
    }

    fn undraft(&self, number: u64) -> Result<(), Error> {
        let title = text(&self.rest.get(&self.at(&format!("pulls/{number}")))?, "/title");
        let marks = ["WIP:", "[WIP]", "Draft:"];
        let title = marks
            .iter()
            .fold(title.as_str(), |t, m| t.strip_prefix(m).unwrap_or(t).trim_start());
        self.put("pulls", number, &json!({"title": title}))
    }

    fn say(&self, number: u64, said: &str) -> Result<(), Error> {
        let at = self.at(&format!("issues/{number}/comments"));
        self.rest.send(Method::POST, &at, &json!({"body": said})).map(drop)
    }

    fn put(&self, what: &str, number: u64, ask: &Value) -> Result<(), Error> {
        let at = self.at(&format!("{what}/{number}"));
        self.rest.send(Method::PATCH, &at, ask).map(drop)
    }

    fn ask(&self, number: u64, method: Method, names: &[String]) -> Result<(), Error> {
        if names.is_empty() {
            return Ok(());
        }
        let at = self.at(&format!("pulls/{number}/requested_reviewers"));
        self.rest.send(method, &at, &json!({"reviewers": names})).map(drop)
    }
}

impl Forge for Gitea {
    fn name(&self) -> &'static str {
        "the web"
    }

    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let personal = matches!(kind, "review" | "mine");
        if personal && !self.rest.signed() {
            return Ok(Vec::new());
        }
        let state = if matches!(kind, "merged" | "closed") {
            "closed"
        } else {
            "open"
        };
        let path = self.at(&format!("pulls?state={state}&sort=recentupdate&limit=50"));
        let mut found = self.rest.list(&path)?;
        if personal {
            let me = self.me()?;
            found.retain(|p| match kind {
                "mine" => text(p, "/user/login") == me,
                _ => many(p, "/requested_reviewers").iter().any(|r| text(r, "/login") == me),
            });
        } else if state == "closed" {
            found.retain(|p| yes(p, "/merged") == (kind == "merged"));
        }
        Ok(found.iter().map(shaped).collect())
    }

    fn pull(&self, number: u64) -> Result<Value, Error> {
        let at = self.at(&format!("pulls/{number}"));
        let pull = self.rest.get(&at)?;
        let mut out = shaped(&pull);
        let reviews = reviews(&self.rest.list(&format!("{at}/reviews"))?);
        set(&mut out, "reviewDecision", super::decision(&reviews));
        set(&mut out, "reviews", reviews);
        set(&mut out, "statusCheckRollup", self.checks(&text(&pull, "/head/sha")));
        set(
            &mut out,
            "comments",
            notes(&self.rest.list(&self.at(&format!("issues/{number}/comments")))?),
        );
        let commit = |c: &Value| {
            let said = text(c, "/commit/message");
            json!({"oid": got(c, "/sha"), "messageHeadline": said.lines().next().unwrap_or_default(),
                   "committedDate": got(c, "/commit/committer/date"),
                   "authors": [{"login": got(c, "/commit/author/name")}]})
        };
        let commits = self.rest.list(&format!("{at}/commits?limit=50"))?;
        set(
            &mut out,
            "commits",
            commits.iter().rev().map(commit).collect::<Vec<Value>>(),
        );
        Ok(out)
    }

    fn diff(&self, number: u64) -> Result<String, Error> {
        self.rest
            .text(Method::GET, &self.at(&format!("pulls/{number}.diff")), None)
    }

    fn remarks(&self, number: u64) -> Result<Vec<Value>, Error> {
        let at = self.at(&format!("pulls/{number}/reviews"));
        let mut out = Vec::new();
        for review in self.rest.list(&at)? {
            if super::number(&review, "/comments_count") > 0 {
                let id = super::number(&review, "/id");
                out.extend(self.rest.list(&format!("{at}/{id}/comments"))?.iter().map(remark));
            }
        }
        Ok(out)
    }

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        match step {
            Move::Comment(said) => self.say(number, said),
            Move::Review { how, text, notes, head } => {
                let event = match how {
                    "approve" => "APPROVED",
                    "request-changes" => "REQUEST_CHANGES",
                    _ => "COMMENT",
                };
                let at = self.at(&format!("pulls/{number}/reviews"));
                let note = |n: &Note| {
                    json!({"path": n.path, "body": n.text, "new_position": n.new.unwrap_or(0),
                           "old_position": if n.new.is_some() { 0 } else { n.line() }})
                };
                let notes: Vec<Value> = notes.iter().map(note).collect();
                let ask =
                    json!({"event": event, "body": text, "comments": notes, "commit_id": head.unwrap_or_default()});
                self.rest.send(Method::POST, &at, &ask).map(drop)
            }
            Move::Merge(merge) => self.merge(number, merge),
            Move::Ready => self.undraft(number),
            Move::Update => {
                let at = self.at(&format!("pulls/{number}/update"));
                self.rest.send(Method::POST, &at, &json!({})).map(drop)
            }
            Move::Edit(words) => self.put("pulls", number, &words.under("title", "body")),
            Move::Base(to) => self.put("pulls", number, &json!({"base": to})),
            Move::Ask { add, drop } => {
                self.ask(number, Method::POST, add)?;
                self.ask(number, Method::DELETE, drop)
            }
            Move::Allow => fail("Let the workflows run on the site itself"),
            Move::Close => self.put("pulls", number, &json!({"state": "closed"})),
            Move::Reopen => self.put("pulls", number, &json!({"state": "open"})),
        }
    }

    fn propose(&self, branch: &str, title: &str, body: &str) -> Result<String, Error> {
        let about = self.rest.get(self.at("").trim_end_matches('/'))?;
        let ask = json!({"head": branch, "base": got(&about, "/default_branch"), "title": title, "body": body});
        let made = self.rest.send(Method::POST, &self.at("pulls"), &ask)?;
        Ok(text(&made, "/html_url"))
    }

    fn standing(&self, link: Option<&str>, branch: &str) -> Option<Value> {
        let pull = if let Some(link) = link {
            self.rest.get(&self.at(&format!("pulls/{}", number_in(link)?))).ok()?
        } else {
            let all = self
                .rest
                .list(&self.at("pulls?state=all&sort=recentupdate&limit=50"))
                .ok()?;
            all.into_iter().find(|p| text(p, "/head/ref") == branch)?
        };
        Some(shaped(&pull))
    }

    fn issues(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let filter = match kind {
            "assigned" | "mine" if !self.rest.signed() => return Ok(Vec::new()),
            "assigned" => format!("state=open&assigned_by={}", escaped(&self.me()?)),
            "mine" => format!("state=open&created_by={}", escaped(&self.me()?)),
            "closed" => "state=closed".to_owned(),
            _ => "state=open".to_owned(),
        };
        let found = self
            .rest
            .list(&self.at(&format!("issues?type=issues&limit=50&{filter}")))?;
        Ok(found.iter().map(shaped).collect())
    }

    fn issue(&self, number: u64) -> Result<Value, Error> {
        let at = self.at(&format!("issues/{number}"));
        let out = shaped(&self.rest.get(&at)?);
        Ok(with(
            out,
            "comments",
            notes(&self.rest.list(&format!("{at}/comments"))?),
        ))
    }

    fn report(&self, title: &str, body: &str) -> Result<u64, Error> {
        let ask = json!({"title": title, "body": body});
        let made = self.rest.send(Method::POST, &self.at("issues"), &ask)?;
        Ok(number(&made, "/number"))
    }

    fn tend(&self, number: u64, step: Step<'_>) -> Result<(), Error> {
        match step {
            Step::Comment(said) => self.say(number, said),
            Step::Edit(words) => self.put("issues", number, &words.under("title", "body")),
            Step::Close => self.put("issues", number, &json!({"state": "closed"})),
            Step::Reopen => self.put("issues", number, &json!({"state": "open"})),
        }
    }
}
