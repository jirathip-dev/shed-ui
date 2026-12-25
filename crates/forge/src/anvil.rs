use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::rest::Rest;
use super::{Can, Forge, Move, Step, Ways, got, number, number_in, set, text, together, with, yes};
use crate::{Error, fail};

const ACTOR: &str = "shed-ui";

/// A repository on an Anvil forge.
pub struct Anvil {
    pub rest: Rest,
    pub repo: String,
}

fn labels(from: &Value) -> Vec<Value> {
    let names = super::many(from, "/labels").iter().filter_map(Value::as_str);
    names.map(|name| json!({"name": name})).collect()
}

fn notes(from: &[Value]) -> Vec<Value> {
    let note = |n: &Value| json!({"author": {"login": got(n, "/author")}, "body": got(n, "/body"), "createdAt": got(n, "/created_at")});
    from.iter().map(note).collect()
}

fn check(from: &Value) -> Value {
    let state = match text(from, "/state").as_str() {
        "success" | "ok" | "pass" | "skipped" => "SUCCESS",
        "pending" | "running" | "queued" => "PENDING",
        _ => "FAILURE",
    };
    json!({"name": got(from, "/name"), "state": state, "workflowName": got(from, "/summary")})
}

impl Anvil {
    fn at(&self, rest: &str) -> String {
        format!("/api/v1/repos/{}/{rest}", escaped(&self.repo))
    }

    fn checks(&self, pull: &Value) -> Vec<Value> {
        let sha = text(pull, "/head_sha");
        let found = self.rest.list(&self.at(&format!("checks/{}", escaped(&sha))));
        found.unwrap_or_default().iter().map(check).collect()
    }

    fn shaped(&self, pull: &Value) -> Value {
        json!({
            "number": got(pull, "/number"), "title": got(pull, "/title"), "body": got(pull, "/body"),
            "state": text(pull, "/state").to_uppercase(), "isDraft": yes(pull, "/draft"), "headRefOid": got(pull, "/head_sha"),
            "headRefName": got(pull, "/head_branch"), "baseRefName": got(pull, "/base_branch"), "updatedAt": got(pull, "/updated_at"),
            "url": format!("{}/{}/pulls/{}", self.rest.web, self.repo, number(pull, "/number")),
            "labels": labels(pull), "createdAt": got(pull, "/created_at"),
        })
    }

    fn issue_shaped(&self, issue: &Value) -> Value {
        json!({
            "number": got(issue, "/number"), "title": got(issue, "/title"), "body": got(issue, "/body"), "labels": labels(issue),
            "state": text(issue, "/state").to_uppercase(), "updatedAt": got(issue, "/updated_at"),
            "createdAt": got(issue, "/created_at"),
            "url": format!("{}/{}/issues/{}", self.rest.web, self.repo, number(issue, "/number")),
        })
    }
}

impl Forge for Anvil {
    fn name(&self) -> &'static str {
        "Anvil"
    }

    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let open = match kind {
            "review" | "mine" => return Ok(Vec::new()),
            "merged" | "closed" => false,
            _ => true,
        };
        let mut found = self.rest.list(&self.at(&format!("prs?open={open}")))?;
        found.retain(|p| text(p, "/state") == kind);
        found.sort_by_key(|p| std::cmp::Reverse(number(p, "/updated_at")));
        found.truncate(50);
        Ok(found.iter().map(|p| self.shaped(p)).collect())
    }

    fn pull(&self, number: u64) -> Result<Value, Error> {
        let pull = self.rest.get(&self.at(&format!("prs/{number}")))?;
        let mut out = self.shaped(&pull);
        set(&mut out, "statusCheckRollup", self.checks(&pull));
        set(
            &mut out,
            "comments",
            notes(&self.rest.list(&self.at(&format!("prs/{number}/comments")))?),
        );
        let [base, head] = ["/base_branch", "/head_sha"].map(|at| escaped(&text(&pull, at)));
        let compare = self.at(&format!("compare/{base}...{head}"));
        if let Ok(between) = self.rest.get(&compare) {
            let commit = |c: &Value| {
                json!({"oid": got(c, "/sha"), "messageHeadline": got(c, "/summary"), "committedDate": got(c, "/committer_time"),
                       "authors": [{"login": got(c, "/author_name")}]})
            };
            set(
                &mut out,
                "commits",
                super::many(&between, "/commits")
                    .iter()
                    .map(commit)
                    .collect::<Vec<Value>>(),
            );
            set(&mut out, "changedFiles", super::many(&between, "/files").len());
            set(&mut out, "additions", got(&between, "/stats/additions"));
            set(&mut out, "deletions", got(&between, "/stats/deletions"));
        }
        Ok(out)
    }

    fn diff(&self, number: u64) -> Result<String, Error> {
        let found = self.rest.get(&self.at(&format!("prs/{number}/diff")))?;
        Ok(text(&found, "/diff"))
    }

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        let mut ask = match step {
            Move::Edit(words) => words.under("title", "body"),
            Move::Ready => json!({"draft": false}),
            _ => Value::Null,
        };
        if ask.is_object() {
            set(&mut ask, "actor", ACTOR);
            let at = self.at(&format!("prs/{number}"));
            return self.rest.send(Method::PATCH, &at, &ask).map(drop);
        }
        let (path, body) = match step {
            Move::Comment(said) => ("comments", json!({"body": said, "author": ACTOR})),
            Move::Review { text, notes, .. } => ("comments", json!({"body": together(text, notes), "author": ACTOR})),
            Move::Merge(merge) if merge.guarded => ("merge", json!({"actor": ACTOR, "allow_main": true})),
            Move::Merge(_) => ("merge", json!({"actor": ACTOR})),
            _ => return fail("Anvil cannot do that"),
        };
        let at = self.at(&format!("prs/{number}/{path}"));
        self.rest.send(Method::POST, &at, &body).map(drop)
    }

    fn propose(&self, branch: &str, title: &str, body: &str) -> Result<String, Error> {
        let known = self.rest.list("/api/v1/repos")?;
        let base = known.iter().find(|r| text(r, "/name") == self.repo);
        let branches = base.map_or(&[][..], |r| super::many(r, "/branches"));
        let staged = branches.iter().any(|b| b == "staging");
        let base = if staged {
            "staging".to_owned()
        } else {
            base.map_or_default(|r| text(r, "/default_branch"))
        };
        let ask = json!({"head_branch": branch, "base_branch": base, "title": title, "body": body, "actor": ACTOR});
        let made = self.rest.send(Method::POST, &self.at("prs"), &ask)?;
        Ok(text(&self.shaped(&made), "/url"))
    }

    fn standing(&self, link: Option<&str>, branch: &str) -> Option<Value> {
        let pull = if let Some(link) = link {
            self.rest.get(&self.at(&format!("prs/{}", number_in(link)?))).ok()?
        } else {
            let all = self.rest.list(&self.at("prs?open=false")).ok()?;
            all.into_iter().find(|p| text(p, "/head_branch") == branch)?
        };
        Some(self.shaped(&pull))
    }

    fn head_of(&self, _: u64, branch: &str) -> String {
        format!("refs/heads/{branch}")
    }

    fn issues(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let open = match kind {
            "assigned" | "mine" => return Ok(Vec::new()),
            _ => kind != "closed",
        };
        let mut found = self.rest.list(&self.at(&format!("issues?open={open}")))?;
        found.retain(|i| (text(i, "/state") == "open") == open);
        found.truncate(50);
        Ok(found.iter().map(|i| self.issue_shaped(i)).collect())
    }

    fn issue(&self, number: u64) -> Result<Value, Error> {
        let at = self.at(&format!("issues/{number}"));
        let out = self.issue_shaped(&self.rest.get(&at)?);
        Ok(with(
            out,
            "comments",
            notes(&self.rest.list(&format!("{at}/comments"))?),
        ))
    }

    fn report(&self, title: &str, body: &str) -> Result<u64, Error> {
        let ask = json!({"title": title, "body": body, "labels": [], "actor": ACTOR});
        let made = self.rest.send(Method::POST, &self.at("issues"), &ask)?;
        Ok(number(&made, "/number"))
    }

    fn tend(&self, number: u64, step: Step<'_>) -> Result<(), Error> {
        let at = self.at(&format!("issues/{number}"));
        let mut ask = match step {
            Step::Comment(said) => {
                let note = json!({"body": said, "author": ACTOR});
                return self.rest.send(Method::POST, &format!("{at}/comments"), &note).map(drop);
            }
            Step::Edit(words) => words.under("title", "body"),
            Step::Close => json!({"state": "closed"}),
            Step::Reopen => json!({"state": "open"}),
        };
        set(&mut ask, "actor", ACTOR);
        self.rest.send(Method::PATCH, &at, &ask).map(drop)
    }

    fn ways(&self) -> Ways {
        &[]
    }

    fn verdicts(&self) -> Ways {
        &[("comment", "Comment")]
    }

    fn can(&self) -> &'static [Can] {
        &[Can::Ready]
    }
}
