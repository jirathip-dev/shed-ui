mod door;
mod draw;
mod letters;

use std::collections::BTreeSet;

use reqwest::Url;
use serde::{Deserialize, Serialize};

pub use door::router;
pub use letters::{Letter, TOTAL};

use crate::auth::{hash, new_id, new_token};
use crate::hub::Hub;
use crate::{Error, fail, now};

const RULES: &str = "guests";
const SHARES: &str = "shares";
/// How long a guest may come back.
pub const LIFE: u64 = 24 * 60 * 60;

/// Whether threads can be shared, and where guests find this computer.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Welcome {
    pub on: bool,
    pub address: String,
}

/// One thread that one guest may read.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Share {
    pub id: String,
    pub thread: String,
    hash: String,
    /// The secret of the link, until somebody opened it.
    pub token: Option<String>,
    seat: Option<String>,
    pub born: u64,
    pub letters: Vec<Letter>,
}

impl Share {
    pub const fn until(&self) -> u64 {
        self.born + LIFE
    }

    pub const fn opened(&self) -> bool {
        self.seat.is_some()
    }
}

fn fitting(address: &str) -> Result<String, Error> {
    let address = address.trim().trim_end_matches('/');
    let fits = |url: &Url| {
        let bare = url.path() == "/" && url.query().is_none() && url.fragment().is_none();
        url.scheme() == "https" && url.host_str().is_some() && url.username().is_empty() && bare
    };
    if address.is_empty() || Url::parse(address).is_ok_and(|u| fits(&u)) {
        return Ok(address.to_owned());
    }
    fail("Give only the https address of this computer, such as https://computer.example.com")
}

impl Hub {
    pub fn welcome(&self) -> Welcome {
        self.world().db.get(RULES).ok().flatten().unwrap_or_default()
    }

    pub fn set_welcome(&self, on: bool, address: &str) -> Result<(), Error> {
        let address = fitting(address)?;
        self.world().db.set(RULES, &Welcome { on, address })
    }

    pub fn shares(&self) -> Vec<Share> {
        self.world().db.get(SHARES).ok().flatten().unwrap_or_default()
    }

    fn with_shares<T>(&self, change: impl FnOnce(&mut Vec<Share>) -> Result<T, Error>) -> Result<T, Error> {
        let world = self.world();
        let mut all: Vec<Share> = world.db.get(SHARES)?.unwrap_or_default();
        let out = change(&mut all)?;
        world.db.set(SHARES, &all)?;
        Ok(out)
    }

    fn with_share<T>(&self, id: &str, change: impl FnOnce(&mut Share) -> Result<T, Error>) -> Result<T, Error> {
        self.with_shares(|all| match all.iter_mut().find(|s| s.id == id && s.until() > now()) {
            Some(share) => change(share),
            None => fail("This link has ended"),
        })
    }

    /// Where the guest of a share goes, while nobody did.
    pub fn guest_link(&self, share: &Share) -> Option<String> {
        let address = Some(self.welcome().address).filter(|a| !a.is_empty());
        let near = || format!("http://127.0.0.1:{}", self.config.port.unwrap_or_default());
        let token = share.token.as_ref()?;
        Some(format!("{}/guest/{}#{token}", address.unwrap_or_else(near), share.id))
    }

    /// Make a link to a thread. The one it had ends.
    pub fn share(&self, thread: &str) -> Result<(), Error> {
        if !self.welcome().on {
            return fail("Turn on guest links first");
        }
        if self.world().thread(thread)?.archived {
            return fail("An archived thread cannot be shared");
        }
        self.end_share(thread)?;
        let token = new_token()?;
        let share = Share {
            id: new_id()?,
            thread: thread.to_owned(),
            hash: hash(&token),
            token: Some(token),
            born: now(),
            ..Share::default()
        };
        self.with_shares(|all| {
            all.push(share);
            Ok(())
        })?;
        self.count_letters(thread)
    }

    fn count_letters(&self, thread: &str) -> Result<(), Error> {
        let shares = self.shares();
        let share = shares.iter().find(|s| s.thread == thread);
        let count = share.map(|s| u32::try_from(s.letters.len()).unwrap_or(u32::MAX));
        if self.world().thread(thread)?.guest != count {
            self.edit(thread, |r| r.thread.guest = count)?;
        }
        Ok(())
    }

    /// Let the guest of a thread out, with all that still waited.
    pub fn end_share(&self, thread: &str) -> Result<(), Error> {
        let ended = self.with_shares(|all| {
            let ended = all.iter().position(|s| s.thread == thread);
            Ok(ended.map(|at| all.remove(at)))
        })?;
        let Some(ended) = ended else { return Ok(()) };
        for letter in &ended.letters {
            self.settle_offer(thread, &letter.id).ok();
            self.drop_letter(letter);
            self.tell_end(thread, &letter.id, "closed");
        }
        self.count_letters(thread)
    }

    /// End the shares whose time is over.
    pub fn mind_shares(&self, now: u64) {
        for share in self.shares().iter().filter(|s| s.until() <= now) {
            self.end_share(&share.thread).ok();
        }
    }

    fn knock(&self, id: &str, token: &str, seat: Option<&str>) -> Result<Option<String>, Error> {
        if self.guest_at(id, seat).is_some() {
            return Ok(None);
        }
        if !self.welcome().on {
            return fail("This link does not work now");
        }
        let new = new_token()?;
        self.with_share(id, |share| {
            if share.hash != hash(token) {
                return fail("This link has ended");
            }
            if share.opened() {
                return fail("This link was opened in another browser. Ask for a new one");
            }
            (share.seat, share.token) = (Some(hash(&new)), None);
            Ok(())
        })?;
        Ok(Some(new))
    }

    fn guest_at(&self, id: &str, seat: Option<&str>) -> Option<Share> {
        let seat = hash(seat?);
        let fits = |s: &Share| s.id == id && s.until() > now() && s.seat.as_ref() == Some(&seat);
        let share = self.shares().into_iter().find(fits)?;
        self.welcome().on.then_some(share)
    }

    /// Whether a path is a file that a guest of the thread sent and nobody decided about.
    pub fn from_guest(&self, thread: &str, path: &std::path::Path) -> bool {
        let shares = self.shares();
        let share = shares.iter().find(|s| s.thread == thread);
        let files = share.into_iter().flat_map(|s| &s.letters).flat_map(|l| &l.files);
        let known: BTreeSet<_> = files.filter_map(|f| self.upload_path(&f.upload).ok()).collect();
        known.contains(path)
    }
}

#[cfg(test)]
mod tests {
    use super::fitting;

    #[test]
    fn an_address_is_a_bare_https_one() {
        assert_eq!(
            fitting(" https://mac.example.com/ ").unwrap(),
            "https://mac.example.com"
        );
        assert_eq!(fitting("").unwrap(), "");
        for bad in [
            "http://mac.example.com",
            "mac.example.com",
            "https://mac.example.com/a",
            "https://me@mac.example.com",
            "javascript:alert(1)",
        ] {
            assert!(fitting(bad).is_err(), "{bad}");
        }
    }
}
