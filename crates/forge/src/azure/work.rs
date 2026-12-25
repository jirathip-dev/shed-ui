use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::{Azure, VERSION, got, many, number, set, text};
use crate::{Error, Step, fail};

const TALK: &str = "api-version=7.1-preview.4";
const ENDED: &str = "('Closed', 'Done', 'Completed', 'Resolved', 'Removed')";
const FIELDS: &str = "System.Title,System.State,System.CreatedBy,System.AssignedTo,System.ChangedDate,\
                      System.CreatedDate,System.Tags,System.WorkItemType";
const KINDS: [&str; 5] = ["Issue", "Bug", "Task", "User Story", "Product Backlog Item"];

fn field(from: &Value, name: &str) -> Value {
    from.get("fields")
        .and_then(|f| f.get(name))
        .cloned()
        .unwrap_or_default()
}

fn word(from: &Value, name: &str) -> String {
    text(&field(from, name), "")
}

fn ended(state: &str) -> bool {
    ENDED.contains(&format!("'{state}'"))
}

fn person(from: &Value, name: &str) -> Value {
    json!({"login": got(&field(from, name), "/displayName")})
}

fn rich(text: &str) -> String {
    let safe = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    safe.replace('\n', "<br>")
}

fn wanted(kind: &str) -> String {
    let open = format!("[System.State] NOT IN {ENDED}");
    let which = match kind {
        "assigned" => format!("{open} AND [System.AssignedTo] = @Me"),
        "mine" => format!("{open} AND [System.CreatedBy] = @Me"),
        "closed" => format!("[System.State] IN {ENDED}"),
        _ => open,
    };
    format!(
        "SELECT [System.Id] FROM WorkItems WHERE [System.TeamProject] = @project AND {which} \
         ORDER BY [System.ChangedDate] DESC"
    )
}

impl Azure {
    fn wit(&self, rest: &str) -> String {
        format!("{}{}/_apis/wit/{rest}", self.home, self.project)
    }

    fn work_shaped(&self, from: &Value) -> Value {
        let id = number(from, "/id");
        let state = word(from, "System.State");
        let tags = word(from, "System.Tags");
        let tags = tags.split(';').map(str::trim).filter(|t| !t.is_empty());
        let labels = [word(from, "System.WorkItemType"), state.clone()]
            .into_iter()
            .chain(tags.map(str::to_owned));
        json!({
            "number": id, "title": field(from, "System.Title"), "fixed": true, "body": field(from, "System.Description"),
            "state": if ended(&state) { "CLOSED" } else { "OPEN" }, "author": person(from, "System.CreatedBy"),
            "assignees": [person(from, "System.AssignedTo")], "updatedAt": field(from, "System.ChangedDate"),
            "createdAt": field(from, "System.CreatedDate"),
            "labels": labels.map(|name| json!({"name": name})).collect::<Vec<Value>>(),
            "url": format!("{}{}{}/_workitems/edit/{id}", self.rest.web, self.home, self.project),
        })
    }

    pub(super) fn work_items(&self, kind: &str) -> Result<Vec<Value>, Error> {
        if !self.rest.signed() {
            return Ok(Vec::new());
        }
        let ask = json!({"query": wanted(kind)});
        let found = self
            .rest
            .send(Method::POST, &self.wit(&format!("wiql?$top=50&{VERSION}")), &ask)?;
        let ids: Vec<u64> = many(&found, "/workItems").iter().map(|w| number(w, "/id")).collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let named: Vec<String> = ids.iter().map(u64::to_string).collect();
        let path = self.wit(&format!("workitems?ids={}&fields={FIELDS}&{VERSION}", named.join(",")));
        let mut items = self.values(&path)?;
        items.sort_by_key(|i| ids.iter().position(|id| *id == number(i, "/id")));
        Ok(items.iter().map(|i| self.work_shaped(i)).collect())
    }

    pub(super) fn work_item(&self, id: u64) -> Result<Value, Error> {
        let mut out = self.work_shaped(&self.rest.get(&self.wit(&format!("workitems/{id}?{VERSION}")))?);
        let path = self.wit(&format!("workItems/{id}/comments?order=asc&{TALK}"));
        let said = self.rest.inside(&path, "/comments")?;
        let shape = |c: &Value| {
            json!({"author": {"login": got(c, "/createdBy/displayName")}, "body": got(c, "/text"),
                   "createdAt": got(c, "/createdDate")})
        };
        set(&mut out, "comments", said.iter().map(shape).collect::<Vec<Value>>());
        Ok(out)
    }

    pub(super) fn new_work_item(&self, title: &str, body: &str) -> Result<u64, Error> {
        let known = self.values(&self.wit(&format!("workitemtypes?{VERSION}")))?;
        let has = |kind: &&str| known.iter().any(|k| text(k, "/name") == *kind);
        let Some(kind) = KINDS.into_iter().find(has) else {
            return fail("This project has no kind of work item that shed-ui can make");
        };
        let ask = json!([
            {"op": "add", "path": "/fields/System.Title", "value": title},
            {"op": "add", "path": "/fields/System.Description", "value": rich(body)},
        ]);
        let path = self.wit(&format!("workitems/${}?{VERSION}", escaped(kind)));
        Ok(number(&self.rest.edit(Method::POST, &path, &ask)?, "/id"))
    }

    fn move_work_item(&self, id: u64, groups: &[&str]) -> Result<(), Error> {
        let at = self.wit(&format!("workitems/{id}?{VERSION}"));
        let kind = word(&self.rest.get(&at)?, "System.WorkItemType");
        let path = self.wit(&format!("workitemtypes/{}/states?{VERSION}", escaped(&kind)));
        let states = self.values(&path)?;
        let of = |group: &&str| states.iter().find(|s| text(s, "/category") == *group);
        let Some(state) = groups.iter().find_map(of) else {
            return fail(format!("A {kind} has no such state here"));
        };
        let ask = json!([{"op": "add", "path": "/fields/System.State", "value": got(state, "/name")}]);
        self.rest.edit(Method::PATCH, &at, &ask).map(drop)
    }

    pub(super) fn tend_work_item(&self, id: u64, step: Step<'_>) -> Result<(), Error> {
        match step {
            Step::Comment(said) => {
                let path = self.wit(&format!("workItems/{id}/comments?{TALK}"));
                let ask = json!({"text": rich(said)});
                self.rest.send(Method::POST, &path, &ask).map(drop)
            }
            Step::Edit(words) => {
                let ask = json!([{"op": "add", "path": "/fields/System.Title", "value": words.title}]);
                let at = self.wit(&format!("workitems/{id}?{VERSION}"));
                self.rest.edit(Method::PATCH, &at, &ask).map(drop)
            }
            Step::Close => self.move_work_item(id, &["Completed", "Resolved"]),
            Step::Reopen => self.move_work_item(id, &["InProgress", "Proposed"]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_asks_for_the_right_work() {
        assert!(wanted("assigned").contains("NOT IN") && wanted("assigned").contains("[System.AssignedTo] = @Me"));
        assert!(!wanted("closed").contains("NOT IN"));
        assert!(ended("Done") && !ended("Doing") && !ended("Active"));
    }

    #[test]
    fn text_stays_text() {
        assert_eq!(rich("a < b\n& c"), "a &lt; b<br>&amp; c");
    }
}
