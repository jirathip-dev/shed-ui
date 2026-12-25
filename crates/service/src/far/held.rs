use std::sync::Arc;
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::blocking::{RequestBuilder, Response};
use serde::{Deserialize, Serialize};

use super::{Computer, QUICK, address, client};
use crate::health::Level as Weight;
use crate::hooks::{Fetch, Fetched, Held, No};
use crate::hub::Hub;
use crate::outside::Level;
use crate::{Error, fail};

const PLACE: &str = "hook-holder";
const WAIT: u64 = 10;
const IDLE: Duration = Duration::from_secs(3);
const LATER: Duration = Duration::from_secs(20);

/// The linked computer that takes web hooks for this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holder {
    pub computer: String,
    pub name: String,
    address: String,
    key: String,
    done: Vec<String>,
    /// Why the last look there failed.
    pub trouble: Option<String>,
}

impl Holder {
    /// The address there of a web hook here.
    pub fn at(&self, key: &str) -> String {
        format!("{}/hook/{}/{key}", self.address, self.key)
    }
}

impl Computer {
    fn passed(&self, request: RequestBuilder) -> Result<Response, Error> {
        let answer = request.bearer_auth(&self.token).send();
        let answer = answer.map_err(|_| Error(format!("{} does not answer", self.name)))?;
        match answer.status() {
            StatusCode::OK => Ok(answer),
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => {
                fail(format!("{} has an older shed-ui. Update it first", self.name))
            }
            StatusCode::UNAUTHORIZED => fail(format!("{} no longer lets this computer do that", self.name)),
            _ => fail(answer.text().unwrap_or_default()),
        }
    }

    fn held(&self, asked: &Fetch) -> Result<Fetched, Error> {
        let to = format!("{}/outside/held", self.url);
        let answer = self.passed(client(QUICK)?.post(to).json(asked))?;
        answer.json().map_err(|e| Error(e.to_string()))
    }
}

impl Hub {
    pub fn holder(&self) -> Option<Holder> {
        self.world().db.get(PLACE).ok().flatten()
    }

    fn with_holder(&self, of: &Holder, change: impl FnOnce(&mut Holder)) -> Result<bool, Error> {
        let world = self.world();
        let now: Option<Holder> = world.db.get(PLACE)?;
        let Some(mut holder) = now.filter(|h| h.key == of.key) else {
            return Ok(false);
        };
        let old = holder.clone();
        change(&mut holder);
        if holder != old {
            world.db.set(PLACE, &holder)?;
        }
        Ok(true)
    }

    /// Have a linked computer take web hooks for this one.
    pub fn hold_hooks(&self, id: &str, at: Option<&str>) -> Result<Holder, Error> {
        let computer = self.computer(id)?;
        if computer.level == Level::Read {
            return fail(format!("This computer may only read on {}", computer.name));
        }
        let address = match at {
            Some(at) => address(at)?,
            None if computer.ssh.is_some() => {
                return fail(format!("Give the address where others reach {}", computer.name));
            }
            None => computer.url.clone(),
        };
        let key = computer.held(&Fetch::default())?.key;
        if self.holder().is_some_and(|h| h.computer != computer.id) {
            self.release_hooks()?;
        }
        let holder = Holder {
            computer: computer.id,
            name: computer.name,
            address,
            key,
            done: Vec::new(),
            trouble: None,
        };
        self.world().db.set(PLACE, &holder)?;
        Ok(holder)
    }

    /// Take web hooks only while this computer is on. Whether the other one knows.
    pub fn release_hooks(&self) -> Result<bool, Error> {
        let Some(holder) = self.holder() else { return Ok(true) };
        self.world().db.remove(PLACE)?;
        let Ok(computer) = self.computer(&holder.computer) else {
            return Ok(true);
        };
        let request = client(QUICK)?.delete(format!("{}/outside/held", computer.url));
        Ok(computer.passed(request).is_ok())
    }

    fn deal_with(self: &Arc<Self>, held: Held) {
        let key = held.key.clone();
        if let Err(No::Broken(why)) = self.called(&key, &held.call()) {
            let told = format!("A held web hook call failed: {why}");
            self.health.journal.write(Weight::Bad, &told);
        }
    }

    /// Fetch the held calls and deal with them. How many there were.
    pub fn fetch_held(self: &Arc<Self>, wait: u64) -> Result<usize, Error> {
        let Some(holder) = self.holder() else { return Ok(0) };
        let done = holder.done.clone();
        let asked = Fetch {
            done: done.clone(),
            wait,
        };
        let got = self.computer(&holder.computer).and_then(|c| c.held(&asked));
        let trouble = got.as_ref().err().map(|e| e.0.clone());
        self.with_holder(&holder, |h| h.trouble = trouble)?;
        let got = got?;
        self.with_holder(&holder, |h| h.done.clear())?;
        if got.key != holder.key {
            self.with_holder(&holder, |h| h.key = got.key)?;
            let told = format!("The web hook addresses on {} changed", holder.name);
            self.health.journal.write(Weight::Bad, &told);
            return Ok(0);
        }
        let new = got.calls.into_iter().filter(|c| !done.contains(&c.id));
        let mut count = 0;
        for held in new {
            let id = held.id.clone();
            if !self.with_holder(&holder, |_| ())? {
                break;
            }
            self.deal_with(held);
            self.with_holder(&holder, |h| h.done.push(id))?;
            count += 1;
        }
        Ok(count)
    }

    /// Keep fetching what the other computer holds, for as long as the service runs.
    pub fn follow_held(self: &Arc<Self>) {
        let hub = Arc::clone(self);
        std::thread::spawn(move || {
            loop {
                if hub.holder().is_none() {
                    std::thread::sleep(IDLE);
                } else if hub.fetch_held(WAIT).is_err() {
                    std::thread::sleep(LATER);
                }
            }
        });
    }
}
