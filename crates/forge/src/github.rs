use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::{Value, json};

use super::account::Gh;
use super::{Can, Forge, Merge, Move, Note, Said, Step, Words, got, many, number, number_in, text as said, trailers};
use crate::{Error, fail, git};

const PULLS: &str = "number,title,author,headRefName,isDraft,updatedAt,reviewDecision,statusCheckRollup,additions,\
                     deletions,state,url,labels,createdAt,baseRefName,headRefOid,isCrossRepository";
const PULL: &str = "number,title,author,headRefName,baseRefName,isDraft,updatedAt,reviewDecision,statusCheckRollup,\
                    additions,deletions,changedFiles,state,url,body,comments,reviews,commits,mergeable,labels,\
                    reviewRequests,assignees,headRefOid,isCrossRepository";
const MERGED: &str = "query($owner: String!, $repo: String!, $number: Int!, $how: PullRequestMergeMethod!) {
    repository(owner: $owner, name: $repo) { pullRequest(number: $number) {
        title: viewerMergeHeadlineText(mergeType: $how) body: viewerMergeBodyText(mergeType: $how) } } }";
const ISSUES: &str = "number,title,author,updatedAt,labels,state,url,assignees,createdAt";
const ISSUE: &str = "number,title,author,updatedAt,labels,state,url,assignees,body,comments,createdAt";

/// A repository on GitHub, by way of its command line run in the project's folder.
pub struct Github {
    pub gh: Gh,
    pub dir: PathBuf,
    pub key: OnceLock<Option<String>>,
}

fn remark(from: &Value) -> Value {
    let old = said(from, "/side") == "LEFT";
    let thread = [number(from, "/in_reply_to_id"), number(from, "/id")];
    let thread = thread.into_iter().find(|id| *id > 0).unwrap_or_default();
    json!({"path": got(from, "/path"), "line": got(from, "/line"), "old": old, "thread": thread.to_string(),
           "author": {"login": got(from, "/user/login")}, "body": got(from, "/body"), "createdAt": got(from, "/created_at")})
}

impl Github {
    fn run_in(&self, dir: &Path, args: &[&str]) -> Result<String, Error> {
        let key = self.key.get_or_init(|| self.gh.key_in(&self.dir));
        let env: Vec<(&str, &str)> = key.iter().map(|k| ("GH_TOKEN", k.as_str())).collect();
        let (ok, out, err) = git::run_with(dir, &self.gh.path.display().to_string(), args, &env)?;
        if ok {
            return Ok(out);
        }
        let why = if err.trim().is_empty() { out } else { err };
        fail(format!("GitHub: {}", why.trim()))
    }

    fn run(&self, args: &[&str]) -> Result<String, Error> {
        self.run_in(&self.dir, args)
    }

    fn json(&self, args: &[&str]) -> Result<Value, Error> {
        Ok(serde_json::from_str(&self.run(args)?)?)
    }

    fn list(&self, what: &str, fields: &str, filter: &[&str]) -> Result<Vec<Value>, Error> {
        let args = [&[what, "list", "--limit", "50", "--json", fields], filter].concat();
        match self.json(&args)? {
            Value::Array(all) => Ok(all),
            _ => fail("GitHub gave no list"),
        }
    }

    fn at(number: u64, rest: &str) -> String {
        format!("repos/{{owner}}/{{repo}}/pulls/{number}/{rest}")
    }

    fn review(
        &self,
        number: u64,
        (how, head): (&str, Option<&str>),
        text: &str,
        notes: &[Note],
    ) -> Result<String, Error> {
        let event = match how {
            "approve" => "APPROVE",
            "request-changes" => "REQUEST_CHANGES",
            _ => "COMMENT",
        };
        let mut words = vec!["api".to_owned(), Self::at(number, "reviews")];
        words.extend(["-f".to_owned(), format!("event={event}")]);
        words.extend(["-f".to_owned(), format!("body={text}")]);
        if let Some(head) = head {
            words.extend(["-f".to_owned(), format!("commit_id={head}")]);
        }
        for note in notes {
            let side = if note.new.is_some() { "RIGHT" } else { "LEFT" };
            words.extend(["-f".to_owned(), format!("comments[][path]={}", note.path)]);
            words.extend(["-F".to_owned(), format!("comments[][line]={}", note.line())]);
            words.extend(["-f".to_owned(), format!("comments[][side]={side}")]);
            words.extend(["-f".to_owned(), format!("comments[][body]={}", note.text)]);
        }
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        self.run(&words)
    }

    fn edit(&self, what: &str, number: u64, words: Words<'_>) -> Result<String, Error> {
        let at = format!("repos/{{owner}}/{{repo}}/{what}/{number}");
        let title = format!("title={}", words.title);
        let body = words.body.map(|b| format!("body={b}"));
        let mut args = vec!["api", "-X", "PATCH", &at, "-f", &title];
        if let Some(body) = &body {
            args.extend(["-f", body]);
        }
        self.run(&args)
    }

    fn ask(&self, number: u64, how: &str, names: &[String]) -> Result<(), Error> {
        if names.is_empty() {
            return Ok(());
        }
        let at = Self::at(number, "requested_reviewers");
        let names: Vec<String> = names.iter().map(|n| format!("reviewers[]={n}")).collect();
        let mut args = vec!["api", "-X", how, &at];
        args.extend(names.iter().flat_map(|n| ["-f", n]));
        self.run(&args).map(drop)
    }

    fn allow(&self, number: &str) -> Result<(), Error> {
        let head = said(
            &self.json(&["pr", "view", number, "--json", "headRefOid"])?,
            "/headRefOid",
        );
        let runs = "repos/{owner}/{repo}/actions/runs";
        let found = self.json(&["api", &format!("{runs}?status=action_required&head_sha={head}")])?;
        let waiting = many(&found, "/workflow_runs");
        if waiting.is_empty() {
            return fail("No workflow waits for a yes");
        }
        waiting.iter().try_for_each(|run| {
            let id = super::number(run, "/id");
            self.run(&["api", "-X", "POST", &format!("{runs}/{id}/approve")])
                .map(drop)
        })
    }

    fn bare(&self, number: &str, how: &str) -> Result<[String; 2], Error> {
        let (number, how) = (format!("number={number}"), format!("how={how}"));
        let query = format!("query={MERGED}");
        let args = ["api", "graphql", "-F", "owner={owner}", "-F", "repo={repo}"];
        let found = self.json(&[&args[..], &["-F", &number, "-f", &how, "-f", &query]].concat())?;
        let part = |key: &str| said(&found, &format!("/data/repository/pullRequest/{key}"));
        Ok([part("title"), trailers::bare(&part("body"))])
    }

    fn merge(&self, number: &str, merge: Merge<'_>) -> Result<String, Error> {
        let (how, kind) = match merge.how {
            "merge" => ("--merge", "MERGE"),
            "rebase" => ("--rebase", ""),
            _ => ("--squash", "SQUASH"),
        };
        let said = (merge.said == Said::Bare && !kind.is_empty()).then(|| self.bare(number, kind));
        let said = said.transpose()?.filter(|[title, _]| !title.is_empty());
        let mut words = vec!["pr", "merge", number, how];
        words.extend(merge.delete.then_some("--delete-branch"));
        words.extend(merge.auto.then_some("--auto"));
        if let Some(head) = merge.head {
            words.extend(["--match-head-commit", head]);
        }
        if let Some([title, body]) = &said {
            words.extend(["--subject", title, "--body", body]);
        }
        self.run(&words)
    }
}

impl Forge for Github {
    fn name(&self) -> &'static str {
        "GitHub"
    }

    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let filter: &[&str] = match kind {
            "review" => &["--search", "review-requested:@me state:open"],
            "mine" => &["--author", "@me"],
            "merged" => &["--state", "merged"],
            "closed" => &["--state", "closed"],
            _ => &["--state", "open"],
        };
        self.list("pr", PULLS, filter)
    }

    fn pull(&self, number: u64) -> Result<Value, Error> {
        self.json(&["pr", "view", &number.to_string(), "--json", PULL])
    }

    fn diff(&self, number: u64) -> Result<String, Error> {
        self.run(&["pr", "diff", &number.to_string(), "--color", "never"])
    }

    fn remarks(&self, number: u64) -> Result<Vec<Value>, Error> {
        let found = self.json(&["api", "--paginate", &Self::at(number, "comments?per_page=100")])?;
        let Value::Array(all) = found else {
            return fail("GitHub gave no list");
        };
        Ok(all.iter().map(remark).collect())
    }

    fn answer(&self, number: u64, thread: &str, text: &str) -> Result<(), Error> {
        let at = Self::at(number, &format!("comments/{thread}/replies"));
        self.run(&["api", &at, "-f", &format!("body={text}")]).map(drop)
    }

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        let whole = number;
        let number = &number.to_string();
        match step {
            Move::Comment(text) => self.run(&["pr", "comment", number, "--body", text]),
            Move::Review { how, text, notes, head } if !notes.is_empty() || head.is_some() => {
                self.review(whole, (how, head), text, notes)
            }
            Move::Review { how, text, .. } => {
                let how = match how {
                    "approve" => "--approve",
                    "request-changes" => "--request-changes",
                    _ => "--comment",
                };
                self.run(&["pr", "review", number, how, "--body", text])
            }
            Move::Merge(merge) => self.merge(number, merge),
            Move::Edit(words) => self.edit("pulls", whole, words),
            Move::Base(to) => {
                let at = format!("repos/{{owner}}/{{repo}}/pulls/{whole}");
                self.run(&["api", "-X", "PATCH", &at, "-f", &format!("base={to}")])
            }
            Move::Ask { add, drop } => {
                self.ask(whole, "POST", add)?;
                self.ask(whole, "DELETE", drop)?;
                return Ok(());
            }
            Move::Allow => return self.allow(number),
            Move::Ready => self.run(&["pr", "ready", number]),
            Move::Update => self.run(&["pr", "update-branch", number]),
            Move::Close => self.run(&["pr", "close", number]),
            Move::Reopen => self.run(&["pr", "reopen", number]),
        }
        .map(drop)
    }

    fn propose(&self, _: &str, title: &str, body: &str) -> Result<String, Error> {
        let out = self.run(&["pr", "create", "--title", title, "--body", body])?;
        let link = out.lines().rev().map(str::trim).find(|l| l.starts_with("https://"));
        link.map(str::to_owned)
            .ok_or_else(|| Error("GitHub did not return a link".into()))
    }

    fn standing(&self, link: Option<&str>, branch: &str) -> Option<Value> {
        if let Some(link) = link {
            return self.json(&["pr", "view", link, "--json", "url,state"]).ok();
        }
        let filter = ["--head", branch, "--state", "all"];
        self.list("pr", "url,state", &filter).ok()?.into_iter().next()
    }

    fn check_out(&self, at: &Path, number: u64, _: &str) -> Result<(), Error> {
        self.run_in(at, &["pr", "checkout", &number.to_string()]).map(drop)
    }

    fn issues(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let filter: &[&str] = match kind {
            "assigned" => &["--assignee", "@me"],
            "mine" => &["--author", "@me"],
            "closed" => &["--state", "closed"],
            _ => &["--state", "open"],
        };
        self.list("issue", ISSUES, filter)
    }

    fn issue(&self, number: u64) -> Result<Value, Error> {
        self.json(&["issue", "view", &number.to_string(), "--json", ISSUE])
    }

    fn report(&self, title: &str, body: &str) -> Result<u64, Error> {
        let link = self.run(&["issue", "create", "--title", title, "--body", body])?;
        number_in(&link).ok_or_else(|| Error("GitHub did not return a link".into()))
    }

    fn revert(&self, number: u64) -> Result<String, Error> {
        let out = self.run(&["pr", "revert", &number.to_string()])?;
        let link = out.lines().rev().map(str::trim).find(|l| l.starts_with("https://"));
        link.map(str::to_owned)
            .ok_or_else(|| Error("GitHub did not return a link".into()))
    }

    fn can(&self) -> &'static [Can] {
        &[
            Can::Ask,
            Can::Base,
            Can::Allow,
            Can::Bare,
            Can::Revert,
            Can::Ready,
            Can::Update,
            Can::Close,
            Can::Reopen,
            Can::Wait,
            Can::Drop,
        ]
    }

    fn tend(&self, number: u64, step: Step<'_>) -> Result<(), Error> {
        let whole = number;
        let number = &number.to_string();
        match step {
            Step::Comment(text) => self.run(&["issue", "comment", number, "--body", text]),
            Step::Edit(words) => self.edit("issues", whole, words),
            Step::Close => self.run(&["issue", "close", number]),
            Step::Reopen => self.run(&["issue", "reopen", number]),
        }
        .map(drop)
    }
}
