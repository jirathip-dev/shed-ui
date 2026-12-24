use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{Forge, Merge, Move, Step, number_in};
use crate::{Error, fail, git};

const PULLS: &str = "number,title,author,headRefName,isDraft,updatedAt,reviewDecision,statusCheckRollup,additions,\
                     deletions,state,url";
const PULL: &str = "number,title,author,headRefName,baseRefName,isDraft,updatedAt,reviewDecision,statusCheckRollup,\
                    additions,deletions,changedFiles,state,url,body,comments,reviews,commits,mergeable,labels,\
                    reviewRequests,assignees";
const ISSUES: &str = "number,title,author,updatedAt,labels,state,url,assignees";
const ISSUE: &str = "number,title,author,updatedAt,labels,state,url,assignees,body,comments,createdAt";

/// A repository on GitHub, by way of its command line run in the project's folder.
pub struct Github {
    pub gh: PathBuf,
    pub dir: PathBuf,
}

impl Github {
    fn run_in(&self, dir: &Path, args: &[&str]) -> Result<String, Error> {
        let (ok, out, err) = git::run(dir, &self.gh.display().to_string(), args)?;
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

    fn merge(&self, number: &str, merge: Merge<'_>) -> Result<String, Error> {
        let how = match merge.how {
            "merge" => "--merge",
            "rebase" => "--rebase",
            _ => "--squash",
        };
        let mut words = vec!["pr", "merge", number, how];
        words.extend(merge.delete.then_some("--delete-branch"));
        words.extend(merge.auto.then_some("--auto"));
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

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        let number = &number.to_string();
        match step {
            Move::Comment(text) => self.run(&["pr", "comment", number, "--body", text]),
            Move::Review { how, text } => {
                let how = match how {
                    "approve" => "--approve",
                    "request-changes" => "--request-changes",
                    _ => "--comment",
                };
                self.run(&["pr", "review", number, how, "--body", text])
            }
            Move::Merge(merge) => self.merge(number, merge),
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

    fn tend(&self, number: u64, step: Step<'_>) -> Result<(), Error> {
        let number = &number.to_string();
        match step {
            Step::Comment(text) => self.run(&["issue", "comment", number, "--body", text]),
            Step::Close => self.run(&["issue", "close", number]),
            Step::Reopen => self.run(&["issue", "reopen", number]),
        }
        .map(drop)
    }
}
