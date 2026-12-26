use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::{Path, PathBuf};

use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::patched::{Piece, patch};
use super::rest::Rest;
use super::{
    Can, Forge, Merge, Move, Step, checked, git, got, many, number, number_in, set, text, together, with, yes,
};
use crate::{Error, fail};

const NEXT: (&str, &str) = ("after", "/next");
const READ_ONLY: &str = "GitCafe lets its issues only be read from here";

/// A repository on this site.
pub struct GitCafe {
    rest: Rest,
    dir: PathBuf,
    repo: String,
}

/// A name for one wish, so that asking twice does it once.
pub fn wish() -> String {
    let some = || RandomState::new().build_hasher().finish();
    let (a, b) = (some(), some());
    format!(
        "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        (b >> 48) & 0xfff,
        b & 0xffff_ffff_ffff
    )
}

fn login(actor: &Value) -> Value {
    let name = ["/handle", "/login"].map(|at| text(actor, at));
    json!({"login": name.into_iter().find(|n| !n.is_empty()).unwrap_or_default()})
}

fn actors(from: &[Value]) -> Vec<Value> {
    from.iter().map(|r| login(&got(r, "/actor"))).collect()
}

fn note(from: &Value) -> Value {
    json!({"author": login(&got(from, "/author")), "body": got(from, "/body"), "createdAt": got(from, "/createdAt")})
}

fn review(from: &Value) -> Value {
    let dropped = !got(from, "/dismissedAt").is_null();
    let state = match text(from, "/verdict").as_str() {
        "approve" if !dropped => "APPROVED",
        "request_changes" if !dropped => "CHANGES_REQUESTED",
        _ => "COMMENTED",
    };
    let mut out = note(from);
    set(&mut out, "submittedAt", got(from, "/createdAt"));
    set(&mut out, "state", state);
    out
}

fn on_a_line(from: &Value) -> bool {
    number(from, "/line") > 0 && !text(from, "/path").is_empty()
}

fn remark(from: &Value) -> Value {
    let mut out = note(from);
    set(&mut out, "path", got(from, "/path"));
    set(&mut out, "line", got(from, "/line"));
    set(&mut out, "old", text(from, "/side") == "left");
    set(&mut out, "thread", got(from, "/threadId"));
    out
}

fn checks(runs: &[Value]) -> Vec<Value> {
    let mut newest: BTreeMap<String, (u64, &Value)> = BTreeMap::new();
    for (at, run) in runs.iter().enumerate() {
        let id: Option<u64> = text(run, "/id").parse().ok();
        let by = ["/name", "/provider", "/githubApp"].map(|p| text(run, p)).join("\n");
        let key = if id.is_some() { by } else { format!("{by}\n{at}") };
        let id = id.unwrap_or_default();
        let held = newest.entry(key).or_insert((id, run));
        if id > held.0 {
            *held = (id, run);
        }
    }
    let check = |(_, run): (u64, &Value)| {
        json!({"name": got(run, "/name"), "state": checked(run), "workflowName": got(run, "/summary"),
               "detailsUrl": got(run, "/detailsUrl")})
    };
    newest.into_values().map(check).collect()
}

fn hunk(from: &Value, out: &mut String) {
    let at = |key: &str| number(from, key);
    let (old, new) = ((at("/oldStart"), at("/oldLines")), (at("/newStart"), at("/newLines")));
    writeln!(out, "@@ -{},{} +{},{} @@", old.0, old.1, new.0, new.1).unwrap_or_default();
    let last = |origin: &str| matches!(origin, "=" | ">" | "<");
    let lines = many(from, "/lines");
    for (at, line) in lines.iter().enumerate() {
        let (origin, content) = (text(line, "/origin"), text(line, "/content"));
        if last(&origin) {
            out.push_str("\\ No newline at end of file\n");
            continue;
        }
        let told = lines.get(at + 1).is_some_and(|l| last(&text(l, "/origin")));
        out.push_str(&origin);
        out.push_str(content.strip_suffix('\n').unwrap_or(&content));
        out.push('\n');
        if !content.ends_with('\n') && !told {
            out.push_str("\\ No newline at end of file\n");
        }
    }
}

fn piece(from: &Value) -> Piece {
    let hunks = many(from, "/hunks");
    let mut said = String::new();
    for h in hunks {
        hunk(h, &mut said);
    }
    Piece {
        was: text(from, "/oldPath"),
        path: text(from, "/path"),
        status: text(from, "/status"),
        hunks: Some(said),
    }
}

impl GitCafe {
    pub fn new(rest: Rest, dir: &Path, repo: &str) -> Self {
        let (dir, repo) = (dir.to_owned(), repo.to_owned());
        Self { rest, dir, repo }
    }

    fn of(repo: &str) -> String {
        let repo: Vec<String> = repo.split('/').map(escaped).collect();
        format!("/api/repos/{}", repo.join("/"))
    }

    fn at(&self, rest: &str) -> String {
        format!("{}{rest}", Self::of(&self.repo))
    }

    fn page(&self, kind: &str, number: u64) -> String {
        format!("{}/{}/{kind}/{number}", self.rest.web, self.repo)
    }

    fn all(&self, rest: &str) -> Result<Vec<Value>, Error> {
        let joint = if rest.contains('?') { '&' } else { '?' };
        self.rest
            .all(&self.at(&format!("{rest}{joint}limit=100")), "/items", NEXT)
    }

    fn raw(&self, number: u64) -> Result<Value, Error> {
        self.rest.get(&self.at(&format!("/pulls/{number}")))
    }

    fn me(&self) -> Result<String, Error> {
        let me = self.rest.get("/api/auth/principal")?;
        Ok(text(&me, "/actorId"))
    }

    fn shaped(&self, from: &Value, kind: &str) -> Value {
        let number = number(from, "/number");
        let merged = !got(from, "/providerMerge").is_null();
        let state = [text(from, "/state"), text(from, "/stateType")].concat().to_uppercase();
        let shut = state == "CLOSED" || !got(from, "/closedAt").is_null();
        let state = match state.as_str() {
            "MERGED" => "MERGED",
            _ if merged => "MERGED",
            _ if shut => "CLOSED",
            _ => "OPEN",
        };
        json!({
            "number": number, "title": got(from, "/title"), "body": got(from, "/description"), "state": state,
            "isDraft": yes(from, "/draft"), "headRefName": got(from, "/sourceBranch"),
            "baseRefName": got(from, "/targetBranch"), "headRefOid": got(from, "/headOid"),
            "isCrossRepository": from.pointer("/sourceRepo/owner").is_some(), "createdAt": got(from, "/createdAt"),
            "updatedAt": got(from, "/updatedAt"), "url": self.page(kind, number),
            "author": login(&got(from, "/author")), "labels": many(from, "/labels"),
            "reviewRequests": actors(many(from, "/reviewers")), "assignees": actors(many(from, "/assignees")),
        })
    }

    fn put(&self, method: Method, number: u64, rest: &str, ask: &Value) -> Result<(), Error> {
        let at = self.at(&format!("/pulls/{number}{rest}"));
        self.rest.send(method, &at, ask).map(drop)
    }

    fn fenced(&self, number: u64) -> Result<Value, Error> {
        Ok(json!({"expectedVersion": got(&self.raw(number)?, "/version")}))
    }

    fn turn(&self, number: u64, how: &str) -> Result<(), Error> {
        self.put(Method::POST, number, &format!("/{how}"), &self.fenced(number)?)
    }

    fn merge(&self, number: u64, merge: Merge<'_>) -> Result<(), Error> {
        let pull = self.raw(number)?;
        let route = text(&pull, "/mergeRoute");
        if route == "unsupported" {
            return fail("GitCafe has no way to merge this pull request");
        }
        let base = if route == "provider" {
            text(&pull, "/observedBaseOid")
        } else {
            let from = format!("refs/heads/{}", text(&pull, "/targetBranch"));
            text(
                &self.rest.get(&self.at(&format!("/commit?ref={}", escaped(&from))))?,
                "/oid",
            )
        };
        let head = merge.head.map_or_else(|| text(&pull, "/headOid"), str::to_owned);
        if base.is_empty() || head.is_empty() {
            return fail("GitCafe does not know the newest commits yet. Try again in a moment");
        }
        let ask = json!({"requestId": wish(), "expectedVersion": got(&pull, "/version"), "headOid": head,
                         "baseOid": base, "strategy": merge.how});
        let at = self.at(&format!("/pulls/{number}/merge"));
        let said = self.rest.send(Method::POST, &at, &ask)?;
        if text(&said, "/state") == "failed" {
            let why = text(&said, "/reason");
            return fail(if why.is_empty() {
                "GitCafe could not merge it".into()
            } else {
                why
            });
        }
        Ok(())
    }

    fn review(&self, number: u64, how: &str, said: &str) -> Result<(), Error> {
        let pull = self.raw(number)?;
        let mut ask = json!({"verdict": how.replace('-', "_"), "commitOid": got(&pull, "/headOid"),
                             "expectedVersion": got(&pull, "/version"), "requestId": wish()});
        if !said.is_empty() {
            set(&mut ask, "body", said);
        }
        self.put(Method::POST, number, "/reviews", &ask)
    }

    fn ask(&self, number: u64, add: &[String], drop: &[String]) -> Result<(), Error> {
        let mut ask = self.fenced(number)?;
        let at = format!("/pulls/{number}");
        let is = |entry: &Value, name: &String| {
            let known = ["/actor/handle", "/actor/login", "/actor/linkedProfile/handle"];
            known.iter().any(|at| text(entry, at).eq_ignore_ascii_case(name))
        };
        let mut now = self.all(&format!("{at}/reviewers"))?;
        now.retain(|r| !drop.iter().any(|name| is(r, name)));
        if !add.is_empty() {
            let could = self.all(&format!("{at}/reviewer-candidates"))?;
            for name in add {
                let Some(found) = could.iter().find(|c| is(c, name)) else {
                    return fail(format!("GitCafe knows no reviewer called {name} here"));
                };
                now.push(found.clone());
            }
        }
        let mut ids: Vec<String> = now.iter().map(|r| text(r, "/id")).collect();
        ids.sort();
        ids.dedup();
        set(&mut ask, "actorIds", ids);
        self.put(Method::PUT, number, "/reviewers", &ask)
    }
}

impl Forge for GitCafe {
    fn name(&self) -> &'static str {
        "GitCafe"
    }

    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let one = |of: &str| Ok::<_, Error>(format!("state=open&{of}={}", escaped(&json!([self.me()?]).to_string())));
        let filter = match kind {
            "review" | "mine" if !self.rest.signed() => return Ok(Vec::new()),
            "review" => one("reviewers")?,
            "mine" => one("authors")?,
            "merged" | "closed" => format!("state={kind}"),
            _ => "state=open".to_owned(),
        };
        let at = self.at(&format!("/pulls?{filter}&sort=newest&limit=50"));
        let found = self.rest.inside(&at, "/items")?;
        Ok(found.iter().map(|p| self.shaped(p, "pulls")).collect())
    }

    fn pull(&self, number: u64) -> Result<Value, Error> {
        let pull = self.raw(number)?;
        let mut out = self.shaped(&pull, "pulls");
        let at = format!("/pulls/{number}");
        let part = |rest: &str| self.all(&format!("{at}/{rest}")).unwrap_or_default();
        set(&mut out, "reviewRequests", actors(&part("reviewers")));
        set(&mut out, "labels", part("labels"));
        let status = self.rest.get(&self.at(&format!("{at}/status"))).unwrap_or_default();
        if text(&status, "/merge/conflicts") == "conflicting" {
            set(&mut out, "mergeable", "CONFLICTING");
        }
        let reviews: Vec<Value> = self.all(&format!("{at}/reviews"))?.iter().map(review).collect();
        set(&mut out, "reviewDecision", super::decision(&reviews));
        set(&mut out, "reviews", reviews);
        let said = self.all(&format!("{at}/comments/"))?;
        let said = said.iter().filter(|c| !on_a_line(c)).map(note);
        set(&mut out, "comments", said.collect::<Vec<_>>());
        let head = text(&pull, "/headOid");
        if !head.is_empty() {
            let runs = self.all(&format!("/commits/{}/checks", escaped(&head)));
            set(&mut out, "statusCheckRollup", checks(&runs.unwrap_or_default()));
        }
        let commit = |c: &Value| json!({"oid": got(c, "/oid"), "messageHeadline": got(c, "/summary"), "committedDate": got(c, "/time")});
        set(
            &mut out,
            "commits",
            part("commits").iter().map(commit).collect::<Vec<_>>(),
        );
        Ok(out)
    }

    fn diff(&self, number: u64) -> Result<String, Error> {
        let version = got(&self.raw(number)?, "/version");
        let at = format!("/pulls/{number}");
        let list = format!("{at}/changes?expectedVersion={version}");
        let mut files = self.all(&list)?;
        let plain = |f: &&Value| !yes(f, "/binary") && !yes(f, "/tooLarge");
        let paths: Vec<Value> = files.iter().filter(plain).map(|f| got(f, "/path")).collect();
        for some in paths.chunks(64) {
            let ask = json!({"paths": some, "expectedVersion": version});
            let whole = self
                .rest
                .send(Method::POST, &self.at(&format!("{at}/diff-files")), &ask)?;
            for file in many(&whole, "/items") {
                let old = files.iter_mut().find(|f| got(f, "/path") == got(file, "/path"));
                if let Some(old) = old {
                    old.clone_from(file);
                }
            }
        }
        Ok(patch(files.iter().map(piece)))
    }

    fn remarks(&self, number: u64) -> Result<Vec<Value>, Error> {
        let mut said = self.all(&format!("/pulls/{number}/comments/"))?;
        said.retain(on_a_line);
        Ok(said.iter().map(remark).collect())
    }

    fn answer(&self, number: u64, thread: &str, said: &str) -> Result<(), Error> {
        let rest = format!("/comments/{}/replies", escaped(thread));
        self.put(Method::POST, number, &rest, &json!({"body": said}))
    }

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        match step {
            Move::Comment(said) => self.put(Method::POST, number, "/comments/", &json!({"body": said})),
            Move::Review { how, text, notes, .. } => self.review(number, how, &together(text, notes)),
            Move::Merge(merge) => self.merge(number, merge),
            Move::Edit(words) => {
                let ask = words.under("title", "description");
                let ask = with(ask, "expectedVersion", got(&self.raw(number)?, "/version"));
                self.put(Method::PATCH, number, "", &ask)
            }
            Move::Ask { add, drop } => self.ask(number, add, drop),
            Move::Ready => self.turn(number, "ready"),
            Move::Close => self.turn(number, "close"),
            Move::Reopen => self.turn(number, "reopen"),
            Move::Base(_) => fail("GitCafe does not move a pull request to another branch"),
            Move::Update => fail("GitCafe does not update a branch. Ask the thread to do it"),
            Move::Allow => fail("GitCafe asks for no such yes"),
        }
    }

    fn propose(&self, branch: &str, title: &str, body: &str) -> Result<String, Error> {
        let about = self.rest.get(&self.at(""))?;
        let mut ask = json!({"repo": got(&about, "/id"), "source": branch, "target": got(&about, "/defaultBranch"),
                             "title": title});
        if !body.trim().is_empty() {
            set(&mut ask, "description", body);
        }
        let made = self.rest.send(Method::POST, &self.at("/pulls"), &ask)?;
        Ok(self.page("pulls", number(&made, "/number")))
    }

    fn standing(&self, link: Option<&str>, branch: &str) -> Option<Value> {
        let pull = if let Some(link) = link {
            self.raw(number_in(link)?).ok()?
        } else {
            let only = escaped(&json!([branch]).to_string());
            let at = self.at(&format!("/pulls?sourceBranches={only}&sort=newest&limit=20"));
            let all = self.rest.inside(&at, "/items").ok()?;
            all.into_iter().find(|p| text(p, "/sourceBranch") == branch)?
        };
        Some(self.shaped(&pull, "pulls"))
    }

    fn head_of(&self, _: u64, branch: &str) -> String {
        format!("refs/heads/{branch}")
    }

    fn check_out(&self, at: &Path, number: u64, branch: &str) -> Result<(), Error> {
        let pull = self.raw(number)?;
        let [owner, name] = ["/sourceRepo/owner", "/sourceRepo/name"].map(|at| text(&pull, at));
        let from = self.head_of(number, branch);
        if !owner.is_empty()
            && let Some(copy) = git::beside(&self.dir, &self.repo, &format!("{owner}/{name}"), "")
        {
            return git::take_from(at, &copy, &from, branch);
        }
        git::take(at, &from, branch)
    }

    fn issues(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let filter = match kind {
            "assigned" | "mine" if !self.rest.signed() => return Ok(Vec::new()),
            "assigned" => format!("statuses=open&assignee={}", escaped(&self.me()?)),
            "mine" => format!("statuses=open&author={}", escaped(&self.me()?)),
            "closed" => "statuses=closed".to_owned(),
            _ => "statuses=open".to_owned(),
        };
        let at = self.at(&format!("/issues/?sort=updated&direction=desc&limit=50&{filter}"));
        let found = self.rest.inside(&at, "/items")?;
        Ok(found.iter().map(|i| self.shaped(i, "issues")).collect())
    }

    fn issue(&self, number: u64) -> Result<Value, Error> {
        let at = format!("/issues/{number}");
        let out = self.shaped(&self.rest.get(&self.at(&at))?, "issues");
        let said = self.all(&format!("{at}/comments/")).unwrap_or_default();
        let out = with(out, "comments", said.iter().map(note).collect::<Vec<_>>());
        Ok(with(out, "readOnly", true))
    }

    fn report(&self, _: &str, _: &str) -> Result<u64, Error> {
        fail(READ_ONLY)
    }

    fn tend(&self, _: u64, _: Step<'_>) -> Result<(), Error> {
        fail(READ_ONLY)
    }

    fn can(&self) -> &'static [Can] {
        &[Can::Ask, Can::Ready, Can::Close, Can::Reopen]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wish_has_its_own_name() {
        let one = wish();
        assert_eq!(one.len(), 36);
        assert_eq!(one.split('-').map(str::len).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
        assert_ne!(one, wish());
    }

    #[test]
    fn lines_of_the_site_become_hunks() {
        let from = json!({"path": "a.txt", "status": "modified", "hunks": [{"oldStart": 1, "oldLines": 2, "newStart": 1,
            "newLines": 2, "lines": [{"origin": " ", "content": "one\n"}, {"origin": "-", "content": "two"},
            {"origin": ">", "content": ""}, {"origin": "+", "content": "2"}]}]});
        let wanted = "@@ -1,2 +1,2 @@\n one\n-two\n\\ No newline at end of file\n+2\n\\ No newline at end of file\n";
        assert_eq!(piece(&from).hunks.as_deref(), Some(wanted));
    }

    #[test]
    fn a_check_that_ran_again_counts_once_and_statuses_all_count() {
        let run =
            |id: &str, name: &str, end: &str| json!({"id": id, "name": name, "status": "completed", "conclusion": end});
        let runs = [
            run("9", "test", "failure"),
            run("10", "test", "success"),
            run("status:a", "ci", "failure"),
            run("status:b", "ci", "success"),
        ];
        let states: Vec<String> = checks(&runs).iter().map(|c| text(c, "/state")).collect();
        assert_eq!(states.len(), 3);
        assert_eq!(states.iter().filter(|s| *s == "FAILURE").count(), 1);
    }
}
