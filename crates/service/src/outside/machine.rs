use serde_json::{Value, json};
use shed_ui_core::{Arg, Block, Command, Outcome, Page, PageCall, Reply, Row};

use super::cli::{Door, Line, say};
use crate::{Error, fail};

impl Door {
    fn ask(&self, call: PageCall) -> Result<Reply, Error> {
        let at = format!("{}/api/v1/call", self.url.trim_end_matches("/mcp"));
        let asked = self.client.post(at).bearer_auth(&self.token);
        let answer = asked.json(&Command::from(call)).send();
        let answer = answer.map_err(|_| Error(format!("shed-ui is not running at {}", self.url)))?;
        let fine = answer.status().is_success();
        let text = answer.text().map_err(|e| Error(e.to_string()))?;
        if fine {
            return Ok(serde_json::from_str(&text)?);
        }
        let told: Value = serde_json::from_str(&text).unwrap_or_default();
        fail(shed_ui_forge::text(&told, "/error"))
    }

    fn page(&self, place: &str) -> Result<Page, Error> {
        match self.ask(PageCall::Show { place: place.into() })? {
            Reply::Page { page } => Ok(*page),
            _ => fail("The service did not answer. Is it another version?"),
        }
    }

    fn act(&self, act: &str, args: &[(&str, &str)]) -> Result<Outcome, Error> {
        let arg = |(key, value): &(&str, &str)| Arg {
            key: (*key).to_owned(),
            value: (*value).to_owned(),
        };
        let args = args.iter().map(arg).collect();
        match self.ask(PageCall::Act { act: act.into(), args })? {
            Reply::Outcome { outcome } => Ok(outcome),
            _ => Ok(Outcome::default()),
        }
    }

    fn linked(&self) -> Result<Vec<(String, Row)>, Error> {
        let rows = self.page("machines")?.blocks.into_iter();
        let linked = |block: Block| {
            let Block::Row(row) = block else { return None };
            let id = row.place.as_deref()?.strip_prefix("computer/")?.to_owned();
            Some((id, row))
        };
        Ok(rows.filter_map(linked).collect())
    }
}

/// The commands for linked computers.
pub fn computer(door: &Door, line: &Line) -> Result<u8, Error> {
    let told = |data: Value| json!({"structuredContent": data});
    match line.word(1, "what to do")? {
        "code" => {
            door.act("outside.code", &[])?;
            let first = door.page("outside")?.blocks.into_iter().next();
            let Some(Block::Row(row)) = first else {
                return fail("No code was made");
            };
            say(line, &told(json!({"code": row.title})), &row.title)?;
        }
        "list" => {
            let all = door.linked()?;
            let words: Vec<String> = all
                .iter()
                .map(|(id, r)| format!("{id} {} {}", r.title, r.about))
                .collect();
            let data = all
                .iter()
                .map(|(id, r)| json!({"id": id, "name": r.title, "address": r.about}));
            say(line, &told(data.collect()), &words.join("\n"))?;
        }
        "link" => {
            let level = Some(line.get("--access")).filter(|a| !a.is_empty()).unwrap_or("ask");
            let given = [
                ("address", line.word(2, "its address")?),
                ("code", line.word(3, "the code from there")?),
                ("level", level),
                ("back", line.get("--back")),
            ];
            let done = door.act("computer.link", &given)?;
            let text = done.text.unwrap_or_default();
            say(line, &told(json!({"text": text, "place": done.place})), &text)?;
        }
        "ssh" => {
            let level = Some(line.get("--access")).filter(|a| !a.is_empty()).unwrap_or("ask");
            let given = [
                ("host", line.word(2, "its SSH address")?),
                ("level", level),
                ("build", line.get("--build")),
            ];
            let done = door.act("computer.ssh", &given)?;
            let text = done.text.unwrap_or_default();
            say(line, &told(json!({"text": text, "place": done.place})), &text)?;
        }
        "forget" => {
            let wanted = line.word(2, "the computer")?;
            let mut all = door.linked()?.into_iter();
            let found = all.find(|(id, row)| id == wanted || row.title.eq_ignore_ascii_case(wanted));
            let Some((id, _)) = found else {
                return fail(format!("No linked computer is called {wanted}"));
            };
            door.act("computer.forget", &[("id", &id)])?;
        }
        verb => return fail(format!("There is no computer {verb}. See shed-ui-service --help")),
    }
    Ok(0)
}
