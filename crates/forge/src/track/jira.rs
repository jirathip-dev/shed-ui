use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::{Remark, Track, adf};
use crate::rest::Rest;
use crate::{Error, Words, fail, got, many, set, text, yes};

const API: &str = "/rest/api/3";
const FIELDS: [&str; 8] = [
    "summary", "status", "project", "reporter", "assignee", "labels", "created", "updated",
];

pub struct Jira {
    pub rest: Rest,
}

fn quoted(word: &str) -> String {
    format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
}

fn wanted(group: &str, kind: &str) -> String {
    let (state, whose) = match kind {
        "closed" => ("=", ""),
        "assigned" => ("!=", " AND assignee = currentUser()"),
        "mine" => ("!=", " AND reporter = currentUser()"),
        _ => ("!=", ""),
    };
    format!(
        "project = {} AND statusCategory {state} Done{whose} ORDER BY updated DESC",
        quoted(group)
    )
}

fn person(from: &Value, at: &str) -> Value {
    json!({"login": got(from, &format!("{at}/displayName"))})
}

fn at(key: &str, rest: &str) -> String {
    format!("{API}/issue/{}{rest}", escaped(key))
}

impl Jira {
    fn shaped(&self, from: &Value) -> Value {
        let ended = text(from, "/fields/status/statusCategory/key") == "done";
        let state = std::iter::once(got(from, "/fields/status/name"));
        let labels = state.chain(many(from, "/fields/labels").iter().cloned());
        json!({
            "key": got(from, "/key"), "title": got(from, "/fields/summary"),
            "url": format!("{}/browse/{}", self.rest.web, text(from, "/key")),
            "body": adf::read(&got(from, "/fields/description")),
            "state": if ended { "CLOSED" } else { "OPEN" }, "author": person(from, "/fields/reporter"),
            "assignees": [person(from, "/fields/assignee")], "createdAt": when(from, "/fields/created"),
            "updatedAt": when(from, "/fields/updated"),
            "labels": labels.map(|name| json!({"name": name})).collect::<Vec<Value>>(),
            "desk": text(from, "/fields/project/projectTypeKey") == "service_desk",
        })
    }

    fn kind(&self, group: &str) -> Result<Value, Error> {
        let path = format!("{API}/issue/createmeta/{}/issuetypes?maxResults=100", escaped(group));
        let kinds = self.rest.inside(&path, "/issueTypes")?;
        let whole: Vec<&Value> = kinds.iter().filter(|k| !yes(k, "/subtask")).collect();
        let task = whole.iter().find(|k| text(k, "/name") == "Task").or(whole.first());
        match task {
            Some(kind) => Ok(json!({"id": got(kind, "/id")})),
            None => fail(format!("Your account may not make issues in {group}")),
        }
    }
}

fn when(from: &Value, at: &str) -> String {
    let stamp = text(from, at);
    match stamp.split_at_checked(stamp.len().saturating_sub(2)) {
        Some((start, minutes)) if !start.ends_with(':') && !stamp.ends_with('Z') => format!("{start}:{minutes}"),
        _ => stamp,
    }
}

impl Track for Jira {
    fn name(&self) -> &'static str {
        "Jira"
    }

    fn place(&self) -> Result<String, Error> {
        self.rest.get(&format!("{API}/myself"))?;
        let (_, host) = self.rest.web.split_once("://").unwrap_or_default();
        Ok(host.to_owned())
    }

    fn groups(&self) -> Result<Vec<(String, String)>, Error> {
        let mut out = Vec::new();
        for page in 0..5 {
            let from = page * 100;
            let path = format!("{API}/project/search?orderBy=name&maxResults=100&startAt={from}");
            let said = self.rest.get(&path)?;
            let found = many(&said, "/values");
            out.extend(found.iter().map(|p| (text(p, "/key"), text(p, "/name"))));
            if found.len() < 100 {
                break;
            }
        }
        Ok(out)
    }

    fn issues(&self, group: &str, kind: &str) -> Result<Vec<Value>, Error> {
        let ask = json!({"jql": wanted(group, kind), "maxResults": 50, "fields": FIELDS});
        let said = self.rest.send(Method::POST, &format!("{API}/search/jql"), &ask)?;
        Ok(many(&said, "/issues").iter().map(|i| self.shaped(i)).collect())
    }

    fn issue(&self, key: &str) -> Result<Value, Error> {
        let fields = FIELDS.join(",");
        let said = self
            .rest
            .get(&at(key, &format!("?fields={fields},description&expand=transitions")))?;
        let mut out = self.shaped(&said);
        let notes = self
            .rest
            .inside(&at(key, "/comment?maxResults=100&orderBy=-created"), "/comments")?;
        let comment = |c: &Value| {
            let inner = got(c, "/jsdPublic") == json!(false);
            let body = adf::read(&got(c, "/body"));
            json!({"author": person(c, "/author"), "createdAt": when(c, "/created"),
                   "body": if inner { format!("*Internal note*\n\n{body}") } else { body }})
        };
        set(
            &mut out,
            "comments",
            notes.iter().rev().map(comment).collect::<Vec<Value>>(),
        );
        set(&mut out, "moves", got(&said, "/transitions"));
        Ok(out)
    }

    fn report(&self, group: &str, title: &str, body: &str) -> Result<String, Error> {
        let mut fields = json!({"project": {"key": group}, "summary": title, "issuetype": self.kind(group)?});
        if !body.trim().is_empty() {
            set(&mut fields, "description", adf::write(body));
        }
        let said = self
            .rest
            .send(Method::POST, &format!("{API}/issue"), &json!({"fields": fields}))?;
        Ok(text(&said, "/key"))
    }

    fn say(&self, key: &str, remark: Remark<'_>) -> Result<(), Error> {
        let mut ask = json!({"body": adf::write(remark.text)});
        let known = self.rest.get(&at(key, "?fields=project"))?;
        if text(&known, "/fields/project/projectTypeKey") == "service_desk" {
            let inner = json!({"key": "sd.public.comment", "value": {"internal": !remark.open}});
            set(&mut ask, "properties", vec![inner]);
        }
        self.rest.send(Method::POST, &at(key, "/comment"), &ask).map(drop)
    }

    fn go(&self, key: &str, state: &str) -> Result<(), Error> {
        let ask = json!({"transition": {"id": state}});
        self.rest.send(Method::POST, &at(key, "/transitions"), &ask).map(drop)
    }

    fn edit(&self, key: &str, words: Words<'_>) -> Result<(), Error> {
        let mut fields = json!({"summary": words.title});
        if let Some(body) = words.body {
            set(&mut fields, "description", adf::write(body));
        }
        self.rest
            .send(Method::PUT, &at(key, ""), &json!({"fields": fields}))
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_asks_for_the_right_issues() {
        assert_eq!(
            wanted("WEB", "assigned"),
            "project = \"WEB\" AND statusCategory != Done AND assignee = currentUser() ORDER BY updated DESC"
        );
        assert!(wanted("A\"B", "closed").starts_with("project = \"A\\\"B\" AND statusCategory = Done"));
    }

    #[test]
    fn a_time_is_read_with_jiras_way_to_write_the_zone() {
        let from = json!({"a": "2026-01-01T10:00:00.000+0700", "b": "2026-01-01T03:00:00Z"});
        let times = ["/a", "/b"].map(|at| crate::time(&json!({"t": when(&from, at)}), "/t"));
        assert_eq!(times, [1_767_236_400; 2]);
    }
}
