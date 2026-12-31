mod after;
mod arrive;
mod begin;
mod crew;
mod errand;
mod held;
mod look;
mod room;
mod seen;
mod send;
mod ssh;
mod tools;
mod wake;
mod watch;
mod word;

use std::path::Path;
use std::time::Duration;

use reqwest::Url;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shed_ui_core::Event;

pub use after::{Way, brought};
pub use arrive::{LARGEST, bring, given, take_file};
pub use errand::{Entry, Errand};
pub use look::{Heard, Rounds, disk as disk_words};
pub use room::{Weight, fleet};
pub use seen::{helpers, start_name};
pub use send::{Trip, Went};
pub use ssh::{shell, warm};
pub use tools::{ABOUT, CARRIED, carried};
pub use wake::Ties;
pub use watch::Desk;
pub use word::Word;

use crate::db::Right;
use crate::hub::Hub;
use crate::outside::{ASKING, Ask, Back, Door, Level, Me, NO_TOOL};
use crate::{Error, fail};

const PLACE: &str = "computers";
const QUICK: Duration = Duration::from_secs(20);
const SLOW: Duration = Duration::from_mins(5);

/// Another computer whose threads this one may use.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    pub id: String,
    pub name: String,
    pub url: String,
    pub level: Level,
    token: String,
    #[serde(default)]
    pub ssh: Option<ssh::Reach>,
}

/// The repository a folder comes from, the same for every way to write its address.
pub fn repository(folder: &Path) -> Option<String> {
    let address = shed_ui_forge::git::remote(folder)?;
    Some(shed_ui_forge::place(&address).to_lowercase())
}

fn address(given: &str) -> Result<String, Error> {
    let given = given.trim();
    let whole = if given.contains("://") {
        given.to_owned()
    } else {
        format!("https://{given}")
    };
    let url = Url::parse(&whole).map_err(|_| Error("That is not an address".into()))?;
    let near = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if url.scheme() != "https" && !near {
        return fail("Use the https address of that computer, such as the one your phone uses");
    }
    if url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() || url.query().is_some() {
        return fail("Give only the address, without a name or a password");
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn client(limit: Duration) -> Result<Client, Error> {
    let made = Client::builder()
        .user_agent("shed-ui")
        .connect_timeout(Duration::from_secs(6))
        .timeout(limit)
        .redirect(reqwest::redirect::Policy::none());
    made.build().map_err(|e| Error(e.to_string()))
}

impl Hub {
    /// The computers this one is linked to.
    pub fn computers(&self) -> Vec<Computer> {
        self.world().db.get(PLACE).ok().flatten().unwrap_or_default()
    }

    /// One of them, by its id or its name.
    pub fn computer(&self, wanted: &str) -> Result<Computer, Error> {
        let all = self.computers();
        let small = wanted.to_lowercase();
        let exact = all.iter().find(|c| c.id == wanted || c.name.to_lowercase() == small);
        let mut close = all.iter().filter(|c| c.name.to_lowercase().contains(&small));
        let found = exact.or_else(|| close.next().filter(|_| close.next().is_none()));
        found.cloned().ok_or_else(|| {
            Error(format!(
                "No linked computer is called {wanted}. Call computers to see them"
            ))
        })
    }

    /// Link another computer with a code from there. With `back` it links itself to this one too.
    pub fn link_computer(
        &self,
        url: &str,
        code: &str,
        level: Level,
        back: Option<&str>,
    ) -> Result<(Computer, Option<String>), Error> {
        let url = address(url)?;
        let back = match back {
            Some(at) => Some(Back {
                url: address(at)?,
                code: self.gate.codes.open()?.0,
            }),
            None => None,
        };
        let ask = Ask {
            code: code.to_owned(),
            from: self.own_id(),
            name: self.config.called(),
            level,
            back,
        };
        let answer = client(SLOW)?.post(format!("{url}/outside/link")).json(&ask).send();
        let answer = answer.map_err(|_| Error(format!("Nothing answers at {url}")))?;
        let status = answer.status();
        let text = answer.text().map_err(|e| Error(e.to_string()))?;
        if status == reqwest::StatusCode::FORBIDDEN {
            return fail(text);
        }
        let me: Option<Me> = serde_json::from_str(&text).ok().filter(|_| status.is_success());
        let me = me.ok_or_else(|| Error(format!("There is no shed-ui at {url}, or an older one")))?;
        let new = Computer {
            id: me.id,
            name: me.name,
            url,
            level,
            token: me.token,
            ssh: None,
        };
        let mut world = self.world();
        let mut all: Vec<Computer> = world.db.get(PLACE)?.unwrap_or_default();
        all.retain(|c| c.id != new.id);
        all.push(new.clone());
        all.sort_by_key(|c| c.name.to_lowercase());
        world.db.set(PLACE, &all)?;
        world.away.remove(&new.id);
        world.follow_links()?;
        self.emit(Event::Resync);
        Ok((new, me.trouble))
    }

    /// Forget a computer, and tell it so when it answers.
    pub fn forget_computer(&self, id: &str) -> Result<(), Error> {
        let gone = self.computer(id)?;
        let told = client(QUICK)?.delete(format!("{}/outside/link", gone.url));
        told.bearer_auth(&gone.token).send().ok();
        {
            let mut world = self.world();
            let mut all: Vec<Computer> = world.db.get(PLACE)?.unwrap_or_default();
            all.retain(|c| c.id != gone.id);
            world.db.set(PLACE, &all)?;
            world.away.remove(&gone.id);
            world.follow_links()?;
            let linked: Vec<String> = all.into_iter().map(|c| c.id).collect();
            world.trouble(&|e| self.emit(e), |known| known.follow(&linked));
        }
        self.emit(Event::Resync);
        Ok(())
    }
}

impl Computer {
    /// The way this computer reaches it.
    pub fn way(&self) -> String {
        let over = |reach: &ssh::Reach| format!("Over SSH, {}", reach.host);
        self.ssh.as_ref().map_or_else(|| self.url.clone(), over)
    }

    /// Have it do something, with at most the rights of `most`.
    pub fn call(&self, most: Level, tool: &str, given: &Value) -> Result<Value, Error> {
        let slow = matches!(tool, "thread_wait" | "thread_start" | "project_add");
        self.call_within(if slow { SLOW } else { QUICK }, most, tool, given)
    }

    fn call_within(&self, limit: Duration, most: Level, tool: &str, given: &Value) -> Result<Value, Error> {
        let door = self.door(limit, most)?;
        door.call(tool, given)
            .map_err(|e| Error(format!("{}: {}", self.name, e.0)))
    }

    fn begin(&self, most: Level, tool: &str, given: &Value) -> Result<Result<Value, Error>, Error> {
        let told = |e: Error| Error(format!("{}: {}", self.name, e.0));
        let door = self.door(SLOW, most)?;
        Ok(door.reach(tool, given).map_err(told)?.map_err(told))
    }

    fn begin_as(&self, right: Right, tool: &str, given: &Value) -> Result<Result<Value, Error>, Error> {
        if right == Right::Full && self.level == Level::Full {
            return self.begin(Level::Full, tool, given);
        }
        let done = self.begin(Level::Ask, &format!("{ASKING}{tool}"), given)?;
        let old = |e: Error| {
            if e.0.contains(NO_TOOL) {
                Error(format!("{} has an older shed-ui. Update it first", self.name))
            } else {
                e
            }
        };
        Ok(done.map_err(old))
    }

    fn door(&self, limit: Duration, most: Level) -> Result<Door, Error> {
        Ok(Door {
            url: format!("{}/mcp", self.url),
            token: self.token.clone(),
            client: client(limit)?,
            most: Some(most.min(self.level)),
        })
    }

    fn projects(&self, most: Level) -> Result<Vec<Value>, Error> {
        let known = self.call(most, "threads", &json!({}))?;
        let all = known.pointer("/structuredContent/projects").and_then(Value::as_array);
        Ok(all.cloned().unwrap_or_default())
    }

    fn copy_of(&self, most: Level, repo: &str) -> Result<Option<String>, Error> {
        let all = self.projects(most)?;
        let found = all.iter().find(|p| p.get("repo").and_then(Value::as_str) == Some(repo));
        Ok(found.map(|p| shed_ui_forge::text(p, "/id")))
    }

    /// Its project for a repository here, or the one with a name.
    pub fn project(&self, most: Level, folder: &Path, named: &str) -> Result<Value, Error> {
        let all = self.projects(most)?;
        let is = |p: &&Value, key: &str, value: &str| {
            p.get(key)
                .and_then(Value::as_str)
                .is_some_and(|v| v.eq_ignore_ascii_case(value))
        };
        let found = if named.is_empty() {
            let here = repository(folder);
            here.and_then(|r| all.iter().find(|p| is(p, "repo", &r)))
        } else {
            all.iter().find(|p| is(p, "name", named) || is(p, "id", named))
        };
        found.cloned().ok_or_else(|| {
            let known: Vec<&str> = all.iter().filter_map(|p| p.get("name")?.as_str()).collect();
            let has = if known.is_empty() {
                "none yet".to_owned()
            } else {
                known.join(", ")
            };
            Error(format!("{} has no such project. It has: {has}", self.name))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_leaves_this_computer_only_with_https() {
        assert_eq!(address("mac.example.ts.net/").unwrap(), "https://mac.example.ts.net");
        assert_eq!(address("http://127.0.0.1:7795").unwrap(), "http://127.0.0.1:7795");
        for bad in [
            "http://mac.example.com",
            "https://me:pass@mac.example.com",
            "https://",
            "https://a.example.com/?x",
        ] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }
}
