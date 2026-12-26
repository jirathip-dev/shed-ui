use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::rest::Rest;
use super::{Can, Forge, Merge, Move, Note, Site, Ways, got, many, number, number_in, set, text, yes};
use crate::{Error, fail};

/// A repository on Bitbucket Cloud.
pub struct Bitbucket {
    rest: Rest,
    at: String,
}

fn who(from: &Value) -> Value {
    let names = ["/nickname", "/display_name", "/username"].map(|at| text(from, at));
    json!({"login": names.into_iter().find(|n| !n.is_empty()).unwrap_or_default()})
}

fn prose(from: &Value, at: &str) -> String {
    let whole = text(from, at);
    let mut parts = whole.split("{:");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        if let Some((_, rest)) = part.split_once('}').filter(|(mark, _)| mark.contains("data-")) {
            out.push_str(rest);
        } else {
            out.push_str("{:");
            out.push_str(part);
        }
    }
    out
}

fn state(from: &Value) -> &'static str {
    match text(from, "/state").as_str() {
        "MERGED" => "MERGED",
        "DECLINED" | "SUPERSEDED" => "CLOSED",
        _ => "OPEN",
    }
}

fn shaped(from: &Value) -> Value {
    json!({
        "number": got(from, "/id"), "title": got(from, "/title"), "body": prose(from, "/description"), "state": state(from),
        "isDraft": yes(from, "/draft"), "headRefOid": got(from, "/source/commit/hash"), "headRefName": got(from, "/source/branch/name"),
        "baseRefName": got(from, "/destination/branch/name"), "updatedAt": got(from, "/updated_on"),
        "createdAt": got(from, "/created_on"), "url": got(from, "/links/html/href"), "author": who(&got(from, "/author")),
        "reviewRequests": many(from, "/reviewers").iter().map(who).collect::<Vec<Value>>(),
        "isCrossRepository": got(from, "/source/repository/full_name") != got(from, "/destination/repository/full_name"),
    })
}

fn verdict(from: &Value) -> Option<Value> {
    let state = match text(from, "/state").as_str() {
        "changes_requested" => "CHANGES_REQUESTED",
        "approved" => "APPROVED",
        _ if yes(from, "/approved") => "APPROVED",
        _ => return None,
    };
    Some(json!({"state": state, "author": who(&got(from, "/user")), "submittedAt": got(from, "/participated_on")}))
}

fn check(from: &Value) -> Value {
    let state = match text(from, "/state").as_str() {
        "SUCCESSFUL" => "SUCCESS",
        "INPROGRESS" => "PENDING",
        _ => "FAILURE",
    };
    let names = [text(from, "/name"), text(from, "/key")];
    let name = names.into_iter().find(|n| !n.is_empty()).unwrap_or_default();
    json!({"name": name, "state": state, "workflowName": got(from, "/description"), "detailsUrl": got(from, "/url")})
}

fn said(from: &Value) -> Value {
    json!({"author": who(&got(from, "/user")), "body": prose(from, "/content/raw"), "createdAt": got(from, "/created_on")})
}

fn root(all: &[Value], of: &Value) -> u64 {
    let (mut id, mut up) = (number(of, "/id"), number(of, "/parent/id"));
    for _ in all {
        let Some(above) = all.iter().find(|c| up > 0 && number(c, "/id") == up) else {
            break;
        };
        (id, up) = (up, number(above, "/parent/id"));
    }
    id
}

pub(crate) fn api(site: &Site) -> Site {
    let web = if site.web.trim_end_matches('/') == "https://bitbucket.org" {
        "https://api.bitbucket.org".to_owned()
    } else {
        site.web.clone()
    };
    Site { web, ..site.clone() }
}

impl Bitbucket {
    pub fn new(site: &Site, repo: &str) -> Self {
        let parts: Vec<String> = repo.split('/').map(escaped).collect();
        Self {
            rest: Rest::new(&api(site)),
            at: format!("/2.0/repositories/{}", parts.join("/")),
        }
    }

    fn pr(&self, number: u64) -> String {
        format!("{}/pullrequests/{number}", self.at)
    }

    fn values(&self, path: &str) -> Result<Vec<Value>, Error> {
        self.rest.inside(path, "/values")
    }

    fn comments(&self, number: u64) -> Result<Vec<Value>, Error> {
        let mut all = self.values(&format!("{}/comments?pagelen=100&sort=created_on", self.pr(number)))?;
        all.retain(|c| !yes(c, "/deleted") && !yes(c, "/pending"));
        Ok(all)
    }

    fn say(&self, number: u64, ask: &Value) -> Result<(), Error> {
        let at = format!("{}/comments", self.pr(number));
        self.rest.send(Method::POST, &at, ask).map(drop)
    }

    fn step(&self, number: u64, verb: &str) -> Result<(), Error> {
        let at = format!("{}/{verb}", self.pr(number));
        self.rest.send(Method::POST, &at, &json!({})).map(drop)
    }

    fn review(&self, number: u64, how: &str, said: &str, notes: &[Note]) -> Result<(), Error> {
        for note in notes {
            let (side, line) = if note.new.is_some() {
                ("to", note.new)
            } else {
                ("from", note.old)
            };
            let place = json!({"path": note.path, side: line});
            self.say(number, &json!({"content": {"raw": note.text}, "inline": place}))?;
        }
        match how {
            "approve" => self.step(number, "approve")?,
            "request-changes" => self.step(number, "request-changes")?,
            _ => (),
        }
        if said.is_empty() {
            return Ok(());
        }
        self.say(number, &json!({"content": {"raw": said}}))
    }

    fn put(&self, number: u64, key: &str, to: Value) -> Result<(), Error> {
        let at = self.pr(number);
        let mut ask = json!({"title": got(&self.rest.get(&at)?, "/title")});
        set(&mut ask, key, to);
        self.rest.send(Method::PUT, &at, &ask).map(drop)
    }

    fn ask(&self, number: u64, add: &[String], drop: &[String]) -> Result<(), Error> {
        let same = |person: &Value, name: &String| {
            let names = ["/nickname", "/display_name", "/username"];
            names.iter().any(|at| text(person, at).eq_ignore_ascii_case(name))
        };
        let now = self.rest.get(&self.pr(number))?;
        let kept = many(&now, "/reviewers").iter();
        let kept = kept.filter(|r| !drop.iter().any(|name| same(r, name)));
        let mut all: Vec<Value> = kept.map(|r| json!({"uuid": got(r, "/uuid")})).collect();
        if !add.is_empty() {
            let team = self.at.split('/').nth(3).unwrap_or_default();
            let known = self.values(&format!("/2.0/workspaces/{team}/members?pagelen=100"))?;
            for name in add {
                let Some(person) = known.iter().map(|m| got(m, "/user")).find(|u| same(u, name)) else {
                    return fail(format!("Nobody in this workspace is called {name}"));
                };
                all.push(json!({"uuid": got(&person, "/uuid")}));
            }
        }
        self.put(number, "reviewers", all.into())
    }

    fn merge(&self, number: u64, merge: Merge<'_>) -> Result<(), Error> {
        if merge.auto {
            return fail("Bitbucket cannot wait for the checks. Merge when they pass");
        }
        let how = match merge.how {
            "squash" => "squash",
            "rebase" => "rebase_fast_forward",
            _ => "merge_commit",
        };
        let ask = json!({"type": "pullrequest", "merge_strategy": how, "close_source_branch": merge.delete});
        let at = format!("{}/merge", self.pr(number));
        self.rest.send(Method::POST, &at, &ask).map(drop)
    }
}

impl Forge for Bitbucket {
    fn name(&self) -> &'static str {
        "Bitbucket"
    }

    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error> {
        let of_me = |field: &str| {
            let me = text(&self.rest.get("/2.0/user")?, "/uuid");
            let asked = format!(r#"state = "OPEN" AND {field} = "{me}""#);
            Ok::<_, Error>(format!("q={}", escaped(&asked)))
        };
        let filter = match kind {
            "review" | "mine" if !self.rest.signed() => return Ok(Vec::new()),
            "review" => of_me("reviewers.uuid")?,
            "mine" => of_me("author.uuid")?,
            "merged" => "state=MERGED".to_owned(),
            "closed" => "state=DECLINED&state=SUPERSEDED".to_owned(),
            _ => "state=OPEN".to_owned(),
        };
        let path = format!("{}/pullrequests?pagelen=50&sort=-updated_on&{filter}", self.at);
        Ok(self.values(&path)?.iter().map(shaped).collect())
    }

    fn pull(&self, number: u64) -> Result<Value, Error> {
        let at = self.pr(number);
        let pull = self.rest.get(&at)?;
        let mut out = shaped(&pull);
        let reviews: Vec<Value> = many(&pull, "/participants").iter().filter_map(verdict).collect();
        set(&mut out, "reviewDecision", super::decision(&reviews));
        set(&mut out, "reviews", reviews);
        let checks = self.values(&format!("{at}/statuses?pagelen=100")).unwrap_or_default();
        set(
            &mut out,
            "statusCheckRollup",
            checks.iter().map(check).collect::<Vec<Value>>(),
        );
        let talk = self.comments(number)?;
        let talk = talk.iter().filter(|c| c.pointer("/inline").is_none());
        set(&mut out, "comments", talk.map(said).collect::<Vec<Value>>());
        let commit = |c: &Value| {
            let names = [text(c, "/author/user/nickname"), text(c, "/author/raw")];
            let name = names.into_iter().find(|n| !n.is_empty()).unwrap_or_default();
            json!({"oid": got(c, "/hash"), "messageHeadline": text(c, "/message").lines().next().unwrap_or_default(),
                   "committedDate": got(c, "/date"), "authors": [{"login": name}]})
        };
        let commits = self.values(&format!("{at}/commits?pagelen=100"))?;
        set(
            &mut out,
            "commits",
            commits.iter().rev().map(commit).collect::<Vec<Value>>(),
        );
        let files = self.values(&format!("{at}/diffstat?pagelen=500")).unwrap_or_default();
        let sum = |key: &str| files.iter().map(|f| super::number(f, key)).sum::<u64>();
        set(&mut out, "additions", sum("/lines_added"));
        set(&mut out, "deletions", sum("/lines_removed"));
        set(&mut out, "changedFiles", files.len());
        Ok(out)
    }

    fn diff(&self, number: u64) -> Result<String, Error> {
        self.rest.text(Method::GET, &format!("{}/diff", self.pr(number)), None)
    }

    fn remarks(&self, number: u64) -> Result<Vec<Value>, Error> {
        let all = self.comments(number)?;
        let remark = |c: &Value| {
            let new = got(c, "/inline/to");
            let old = new.is_null();
            let line = if old { got(c, "/inline/from") } else { new };
            let mut out = said(c);
            set(&mut out, "path", got(c, "/inline/path"));
            set(&mut out, "line", line);
            set(&mut out, "old", old);
            set(&mut out, "thread", root(&all, c).to_string());
            out
        };
        let on_lines = all.iter().filter(|c| c.pointer("/inline").is_some());
        Ok(on_lines.map(remark).collect())
    }

    fn answer(&self, number: u64, thread: &str, text: &str) -> Result<(), Error> {
        let Ok(id) = thread.parse::<u64>() else {
            return fail("That comment is gone");
        };
        self.say(number, &json!({"content": {"raw": text}, "parent": {"id": id}}))
    }

    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error> {
        match step {
            Move::Comment(said) => self.say(number, &json!({"content": {"raw": said}})),
            Move::Review { how, text, notes, .. } => self.review(number, how, text, notes),
            Move::Merge(merge) => self.merge(number, merge),
            Move::Ready => self.put(number, "draft", false.into()),
            Move::Edit(words) => {
                let ask = words.under("title", "description");
                self.rest.send(Method::PUT, &self.pr(number), &ask).map(drop)
            }
            Move::Base(to) => {
                let title = text(&self.rest.get(&self.pr(number))?, "/title");
                let ask = json!({"title": title, "destination": {"branch": {"name": to}}});
                self.rest.send(Method::PUT, &self.pr(number), &ask).map(drop)
            }
            Move::Ask { add, drop } => self.ask(number, add, drop),
            Move::Allow => fail("Bitbucket asks for no such yes"),
            Move::Close => self.step(number, "decline"),
            Move::Update => fail("Bitbucket does not update a branch. Ask the thread to do it"),
            Move::Reopen => fail("Bitbucket cannot open a declined pull request again"),
        }
    }

    fn propose(&self, branch: &str, title: &str, body: &str) -> Result<String, Error> {
        let ask = json!({"title": title, "description": body, "source": {"branch": {"name": branch}}});
        let made = self
            .rest
            .send(Method::POST, &format!("{}/pullrequests", self.at), &ask)?;
        Ok(text(&made, "/links/html/href"))
    }

    fn standing(&self, link: Option<&str>, branch: &str) -> Option<Value> {
        let pull = if let Some(link) = link {
            self.rest.get(&self.pr(number_in(link)?)).ok()?
        } else {
            let asked = format!("source.branch.name = \"{}\"", branch.replace('"', ""));
            let states = "state=OPEN&state=MERGED&state=DECLINED";
            let path = format!(
                "{}/pullrequests?pagelen=1&sort=-updated_on&{states}&q={}",
                self.at,
                escaped(&asked)
            );
            self.values(&path).ok()?.into_iter().next()?
        };
        Some(shaped(&pull))
    }

    fn head_of(&self, _: u64, branch: &str) -> String {
        format!("refs/heads/{branch}")
    }

    fn ways(&self) -> Ways {
        &[
            ("merge", "Merge commit"),
            ("squash", "Squash into one commit"),
            ("rebase", "Rebase and fast-forward"),
        ]
    }

    fn can(&self) -> &'static [Can] {
        &[Can::Ask, Can::Base, Can::Ready, Can::Close, Can::Drop]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_for_link_cards_are_left_out() {
        let from = json!({"d": "[a](b){: data-inline-card='' } and `{: x }`"});
        assert_eq!(prose(&from, "/d"), "[a](b) and `{: x }`");
    }

    #[test]
    fn a_reply_belongs_to_the_first_comment_of_its_thread() {
        let all = [
            json!({"id": 1}),
            json!({"id": 2, "parent": {"id": 1}}),
            json!({"id": 3, "parent": {"id": 2}}),
        ];
        assert_eq!(all.iter().map(|c| root(&all, c)).collect::<Vec<_>>(), [1, 1, 1]);
        let lost = json!({"id": 9, "parent": {"id": 8}});
        assert_eq!(root(&all, &lost), 9);
    }
}
