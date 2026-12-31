mod after;
mod arrive;
mod begin;
mod crew;
mod errand;
mod held;
mod list;
mod look;
mod room;
mod seen;
mod send;
mod shown;
mod ssh;
mod tools;
mod wake;
mod watch;
mod word;

use std::path::Path;
use std::time::Duration;

use reqwest::Url;
use reqwest::blocking::{Client, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shed_ui_core::Event;

pub use after::{Way, brought};
pub use arrive::{LARGEST, asked, bring, given, take_file};
pub use errand::{Entry, Errand};
pub use list::{KEY as LISTED, Pages};
pub use look::{Heard, Rounds, disk as disk_words};
pub use room::{Weight, fleet};
pub use seen::{helpers, start_name};
pub use send::{Trip, Went};
pub use shown::{Repos, list};
pub use ssh::{shell, warm};
pub use tools::{ABOUT, CARRIED, carried};
pub use wake::Ties;
pub use watch::Desk;
pub use word::Word;

use crate::db::Right;
use crate::hub::Hub;
use crate::outside::{ASKING, Ask, Back, Door, HAND, Level, Me, NO_TOOL};
use crate::{Error, fail};

const PLACE: &str = "computers";
const OWN: &str = "own.address";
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
    /// Whether the person does no more there from here than the link allows, whatever that computer would let them do.
    #[serde(default)]
    pub off: bool,
}

/// The repository a folder comes from, the same for every way to write its address.
pub fn repository(folder: &Path) -> Option<String> {
    let address = shed_ui_forge::git::remote(folder)?;
    Some(shed_ui_forge::place(&address).to_lowercase())
}

fn matching<'a>(all: &'a [Value], address: &str) -> Option<&'a Value> {
    let exact = shed_ui_forge::place_with_port(address).to_lowercase();
    let old = shed_ui_forge::place(address).to_lowercase();
    let mut matches = all.iter().filter(|p| match p.get("repository") {
        Some(repo) => repo == &exact,
        None => p.get("repo").and_then(Value::as_str) == Some(old.as_str()),
    });
    let first = matches.next()?;
    (first.get("repository").is_some() || matches.next().is_none()).then_some(first)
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

    /// Remember the https address at which an app reached this computer, for links from others.
    pub fn known_at(&self, base: &str) {
        if base.starts_with("https://") && self.own_address().as_deref() != Some(base) {
            self.world().db.set(OWN, &base).ok();
        }
    }

    /// The https address of this computer, once an app came that way.
    pub fn own_address(&self) -> Option<String> {
        self.world().db.get(OWN).ok().flatten()
    }

    /// Link another computer with a code from there. With `back` it links itself to this one too. `trusted`: what the person does here counts there like their own hand.
    pub fn link_computer(
        &self,
        url: &str,
        code: &str,
        (level, trusted): (Level, bool),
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
            trusted,
            back,
        };
        let before = self.computers();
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
            off: false,
        };
        self.keep_link(&new, before)?;
        self.emit(Event::Resync);
        Ok((new, me.trouble))
    }

    fn keep_link(&self, new: &Computer, mut before: Vec<Computer>) -> Result<(), Error> {
        let last = |all: &[Computer]| all.iter().find(|c| c.id == new.id).map(|c| c.token.clone());
        loop {
            let mut world = self.world();
            let mut all: Vec<Computer> = world.db.get(PLACE)?.unwrap_or_default();
            if last(&all) != last(&before) {
                drop(world);
                if !new.takes_us() {
                    return fail(format!("{} was linked again meanwhile, and that link stays", new.name));
                }
                before = all;
                continue;
            }
            all.retain(|c| c.id != new.id);
            all.push(new.clone());
            all.sort_by_key(|c| c.name.to_lowercase());
            world.db.set(PLACE, &all)?;
            world.away.remove(&new.id);
            world.follow_links()?;
            return Ok(());
        }
    }

    /// Say whether what the person does here in the threads of a computer may count there like their own hand.
    pub fn hand_there(&self, id: &str, on: bool) -> Result<(), Error> {
        {
            let world = self.world();
            let mut all: Vec<Computer> = world.db.get(PLACE)?.unwrap_or_default();
            all.iter_mut().filter(|c| c.id == id).for_each(|c| c.off = !on);
            world.db.set(PLACE, &all)?;
        }
        self.pages.anew(&self.computer(id)?);
        self.emit(Event::Resync);
        Ok(())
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
            world.there.remove(&gone.id);
            world.db.set(LISTED, &world.there)?;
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

    fn by_hand(&self, request: RequestBuilder) -> RequestBuilder {
        let request = request.bearer_auth(&self.token);
        if self.off { request } else { request.header(HAND, "1") }
    }

    /// Have it do what the person here asks for in an app. It decides whether that counts for more than the link does.
    pub fn have(&self, tool: &str, given: &Value) -> Result<Value, Error> {
        let door = Door {
            hand: !self.off,
            ..self.door(if tool == "thread_start" { SLOW } else { QUICK }, self.level)?
        };
        door.call(tool, given)
            .map_err(|e| Error(format!("{}: {}", self.name, e.0)))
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

    fn begin_by_hand(&self, most: Level, tool: &str, given: &Value) -> Result<Result<Value, Error>, Error> {
        let told = |e: Error| Error(format!("{}: {}", self.name, e.0));
        let door = Door {
            hand: !self.off,
            ..self.door(SLOW, most)?
        };
        Ok(door.reach(tool, given).map_err(told)?.map_err(told))
    }

    fn door(&self, limit: Duration, most: Level) -> Result<Door, Error> {
        Ok(Door {
            url: format!("{}/mcp", self.url),
            token: self.token.clone(),
            client: client(limit)?,
            most: Some(most.min(self.level)),
            hand: false,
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
            shed_ui_forge::git::remote(folder).and_then(|r| matching(&all, &r))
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
    fn starts_match_the_port_or_a_single_legacy_project() {
        let address = "ssh://git@example.org:2222/team/app.git";
        let old = json!({"repo": "example.org/team/app"});
        let all = [old.clone(), old];
        assert_eq!(matching(std::slice::from_ref(&all[0]), address), all.first());
        assert!(matching(&all, address).is_none());
        let [mut first, mut second] = all;
        first["repository"] = json!("example.org:2221/team/app");
        second["repository"] = json!("example.org:2222/team/app");
        let all = [first, second];
        assert_eq!(matching(&all, address), all.last());
        assert!(matching(std::slice::from_ref(&all[0]), address).is_none());
    }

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
