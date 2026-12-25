use reqwest::Method;
use serde_json::{Value, json};

use super::{Remark, Track};
use crate::rest::Rest;
use crate::{Error, Words, fail, got, many, set, text};

const ENDED: [&str; 3] = ["completed", "canceled", "duplicate"];
const FIELDS: &str = "identifier title url createdAt updatedAt state { id name type } team { key } \
                      creator { displayName } botActor { name } assignee { displayName } labels { nodes { name } }";

pub struct Linear {
    pub rest: Rest,
}

fn person(from: &Value) -> Value {
    let name = [text(from, "/displayName"), text(from, "/name")];
    json!({"login": name.into_iter().find(|n| !n.is_empty()).unwrap_or_default()})
}

fn by(from: &Value, person_at: &str) -> Value {
    let who = got(from, person_at);
    person(&if who.is_null() { got(from, "/botActor") } else { who })
}

fn shaped(from: &Value) -> Value {
    let ended = ENDED.contains(&text(from, "/state/type").as_str());
    let state = std::iter::once(json!({"name": got(from, "/state/name")}));
    let labels = state.chain(many(from, "/labels/nodes").iter().cloned());
    json!({
        "key": got(from, "/identifier"), "title": got(from, "/title"), "url": got(from, "/url"),
        "body": got(from, "/description"), "state": if ended { "CLOSED" } else { "OPEN" },
        "author": by(from, "/creator"), "assignees": [person(&got(from, "/assignee"))],
        "createdAt": got(from, "/createdAt"), "updatedAt": got(from, "/updatedAt"),
        "labels": labels.collect::<Vec<Value>>(),
    })
}

fn wanted(group: &str, kind: &str) -> Value {
    let state = if kind == "closed" { "in" } else { "nin" };
    let mut filter = json!({"team": {"key": {"eq": group}}, "state": {"type": {state: ENDED}}});
    let me = json!({"isMe": {"eq": true}});
    match kind {
        "assigned" => set(&mut filter, "assignee", me),
        "mine" => set(&mut filter, "creator", me),
        _ => {}
    }
    filter
}

impl Linear {
    fn update(&self, key: &str, input: &Value) -> Result<(), Error> {
        let query =
            "mutation($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, input: $input) { success } }";
        self.done(query, &json!({"id": key, "input": input}), "issueUpdate")
            .map(drop)
    }

    fn ask(&self, query: &str, given: &Value) -> Result<Value, Error> {
        let ask = json!({"query": query, "variables": given});
        let said = self.rest.send(Method::POST, "/graphql", &ask)?;
        match many(&said, "/errors").first() {
            Some(error) => fail(format!("Linear: {}", text(error, "/message"))),
            None => Ok(got(&said, "/data")),
        }
    }

    fn done(&self, query: &str, given: &Value, name: &str) -> Result<Value, Error> {
        let said = got(&self.ask(query, given)?, &format!("/{name}"));
        if got(&said, "/success") == json!(true) {
            Ok(said)
        } else {
            fail("Linear did not do it")
        }
    }

    fn id(&self, key: &str) -> Result<String, Error> {
        let said = self.ask("query($id: String!) { issue(id: $id) { id } }", &json!({"id": key}))?;
        match text(&said, "/issue/id") {
            id if id.is_empty() => fail(format!("There is no {key}")),
            id => Ok(id),
        }
    }
}

impl Track for Linear {
    fn name(&self) -> &'static str {
        "Linear"
    }

    fn place(&self) -> Result<String, Error> {
        let said = self.ask("query { organization { urlKey } }", &json!({}))?;
        Ok(text(&said, "/organization/urlKey"))
    }

    fn groups(&self) -> Result<Vec<(String, String)>, Error> {
        let said = self.ask("query { teams(first: 250) { nodes { key name } } }", &json!({}))?;
        let teams = many(&said, "/teams/nodes").iter();
        Ok(teams.map(|t| (text(t, "/key"), text(t, "/name"))).collect())
    }

    fn issues(&self, group: &str, kind: &str) -> Result<Vec<Value>, Error> {
        let query = format!(
            "query($filter: IssueFilter!) {{ issues(first: 50, filter: $filter, orderBy: updatedAt) \
             {{ nodes {{ {FIELDS} }} }} }}"
        );
        let said = self.ask(&query, &json!({"filter": wanted(group, kind)}))?;
        Ok(many(&said, "/issues/nodes").iter().map(shaped).collect())
    }

    fn issue(&self, key: &str) -> Result<Value, Error> {
        let query = format!(
            "query($id: String!) {{ issue(id: $id) {{ {FIELDS} description \
             team {{ states(first: 100) {{ nodes {{ id name position }} }} }} \
             comments(first: 100, orderBy: createdAt) {{ nodes {{ body createdAt user {{ displayName }} \
             botActor {{ name }} }} }} }} }}"
        );
        let said = got(&self.ask(&query, &json!({"id": key}))?, "/issue");
        if said.is_null() {
            return fail(format!("There is no {key}"));
        }
        let mut out = shaped(&said);
        let comment = |c: &Value| {
            json!({"author": by(c, "/user"), "body": got(c, "/body"),
                                          "createdAt": got(c, "/createdAt")})
        };
        let mut notes: Vec<Value> = many(&said, "/comments/nodes").iter().map(comment).collect();
        notes.sort_by_key(|c| text(c, "/createdAt"));
        set(&mut out, "comments", notes);
        let mut states = many(&said, "/team/states/nodes").to_vec();
        let place = |s: &Value| got(s, "/position").as_f64().unwrap_or_default();
        states.sort_by(|a, b| place(a).total_cmp(&place(b)));
        let now = text(&said, "/state/id");
        states.retain(|s| text(s, "/id") != now);
        set(&mut out, "moves", states);
        Ok(out)
    }

    fn report(&self, group: &str, title: &str, body: &str) -> Result<String, Error> {
        let find = "query($key: String!) { teams(first: 1, filter: { key: { eq: $key } }) { nodes { id } } }";
        let team = text(&self.ask(find, &json!({"key": group}))?, "/teams/nodes/0/id");
        if team.is_empty() {
            return fail(format!("Linear has no team {group}"));
        }
        let query =
            "mutation($input: IssueCreateInput!) { issueCreate(input: $input) { success issue { identifier } } }";
        let given = json!({"input": {"teamId": team, "title": title, "description": body}});
        Ok(text(&self.done(query, &given, "issueCreate")?, "/issue/identifier"))
    }

    fn say(&self, key: &str, remark: Remark<'_>) -> Result<(), Error> {
        let query = "mutation($input: CommentCreateInput!) { commentCreate(input: $input) { success } }";
        let given = json!({"input": {"issueId": self.id(key)?, "body": remark.text}});
        self.done(query, &given, "commentCreate").map(drop)
    }

    fn go(&self, key: &str, state: &str) -> Result<(), Error> {
        self.update(key, &json!({"stateId": state}))
    }

    fn edit(&self, key: &str, words: Words<'_>) -> Result<(), Error> {
        self.update(key, &words.under("title", "description"))
    }
}
