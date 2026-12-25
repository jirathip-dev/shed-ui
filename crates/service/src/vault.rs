use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use shed_client::Calls as _;

use crate::hub::Hub;
use crate::{Error, fail};

const SIGN: &str = "op://";
const ACCOUNT: &str = "vault account";
const PATIENCE: Duration = Duration::from_secs(45);
const TICK: Duration = Duration::from_millis(40);
const FRESH: Duration = Duration::from_mins(10);
const SULK: Duration = Duration::from_secs(20);

type Found = (Instant, Result<String, String>);

/// What was read from 1Password a moment ago. It is only ever in memory.
#[derive(Default)]
pub struct Vault(Mutex<BTreeMap<String, Found>>);

/// Whether a value only says where the real one is.
pub fn refers(value: &str) -> bool {
    reference(value).is_some()
}

fn reference(value: &str) -> Option<(&str, &str)> {
    let (before, path) = value.split_at(value.find(SIGN)?);
    let whole = path
        .trim_start_matches(SIGN)
        .split('/')
        .filter(|p| !p.is_empty())
        .count()
        > 2;
    let fits = whole && !path.contains(char::is_control) && (before.is_empty() || before.ends_with(':'));
    fits.then_some((before, path))
}

fn read(op: &Path, account: Option<&str>, path: &str) -> Result<String, String> {
    let mut asked = Command::new(op);
    asked.args(["read", "--no-newline"]);
    if let Some(account) = account {
        asked.args(["--account", account]);
    }
    let asked = asked.arg(path).stdin(Stdio::null()).stdout(Stdio::piped());
    let mut asked = asked.stderr(Stdio::piped()).spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "Install the 1Password command line, op, on this computer first".to_owned(),
        _ => e.to_string(),
    })?;
    let until = Instant::now() + PATIENCE;
    while asked.try_wait().map_err(|e| e.to_string())?.is_none() {
        if Instant::now() > until {
            asked.kill().ok();
            asked.wait().ok();
            return Err("1Password did not answer. Unlock it on this computer and try again".into());
        }
        std::thread::sleep(TICK);
    }
    let answer = asked.wait_with_output().map_err(|e| e.to_string())?;
    if !answer.status.success() {
        let why = String::from_utf8_lossy(&answer.stderr);
        return Err(format!("1Password: {}", crate::writer::cut(why.trim(), 300)));
    }
    let value = String::from_utf8(answer.stdout).map_err(|_| "That is not text in 1Password".to_owned())?;
    if value.is_empty() {
        return Err("That field is empty in 1Password".into());
    }
    Ok(value)
}

impl Vault {
    fn get(&self, path: &str, ask: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, found)) = known.get(path) {
            let life = if found.is_ok() { FRESH } else { SULK };
            if at.elapsed() < life {
                return found.clone();
            }
        }
        let found = ask();
        known.insert(path.to_owned(), (Instant::now(), found.clone()));
        found
    }

    fn forget(&self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }
}

impl Hub {
    /// The 1Password account to read from, when there are several.
    pub fn vault_account(&self) -> Option<String> {
        self.world().db.get(ACCOUNT).ok().flatten()
    }

    pub fn set_vault_account(&self, account: Option<&str>) -> Result<(), Error> {
        self.vault.forget();
        let world = self.world();
        match account {
            Some(account) => world.db.set(ACCOUNT, &account),
            None => world.db.remove(ACCOUNT),
        }
    }

    /// Read everything again the next time it is needed.
    pub fn forget_vault(&self) {
        self.vault.forget();
    }

    /// The value itself, from 1Password when it only says where that is.
    pub fn opened(&self, value: &str) -> Result<String, Error> {
        let Some((before, path)) = reference(value) else {
            return Ok(value.to_owned());
        };
        let account = self.vault_account();
        let found = self.vault.get(path, || read(&self.config.op, account.as_deref(), path));
        found.map(|v| format!("{before}{v}")).map_err(Error)
    }

    /// The values a project gives its agents, terminals and commands. Not for use while the world is held.
    pub fn values_for(&self, project: Option<&str>) -> Result<BTreeMap<String, String>, Error> {
        let values = self.world().values_of(project)?;
        let open = |(name, value): (String, String)| {
            let value = self.opened(&value).map_err(|e| Error(format!("{name}: {}", e.0)))?;
            Ok((name, value))
        };
        values.into_iter().map(open).collect()
    }

    /// Give shed a value to keep. It reads its own, so it cannot follow a reference.
    pub fn give_shed(&self, scope: Option<&str>, name: &str, value: String) -> Result<(), Error> {
        if refers(&value) {
            return fail("shed keeps this one itself and cannot read 1Password. Give it the value");
        }
        Ok(self.shed().secret_set(scope, name, value)?)
    }

    /// Every reference that is in use, with what uses it.
    pub fn references(&self) -> BTreeMap<String, BTreeSet<String>> {
        let (sites, trackers) = (self.sites(), self.trackers());
        let mut used: Vec<(String, String)> = Vec::new();
        used.extend(sites.into_iter().filter_map(|s| Some((s.token?, s.web))));
        used.extend(trackers.into_iter().map(|t| (t.token, t.name)));
        used.extend(self.scribe().map(|s| (s.key, "Speech".to_owned())));
        used.extend(self.pen().map(|p| (p.key, "Titles and commit messages".to_owned())));
        let world = self.world();
        for project in &world.projects {
            let values = world.values_of(Some(&project.id)).unwrap_or_default();
            used.extend(
                values
                    .into_iter()
                    .map(|(k, v)| (v, format!("{} in {}", k, project.name))),
            );
        }
        let mut all: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (value, user) in used {
            if let Some((_, path)) = reference(&value) {
                all.entry(path.to_owned()).or_default().insert(user);
            }
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_stands_alone_or_after_a_name() {
        assert_eq!(reference("op://Work/Forge/token"), Some(("", "op://Work/Forge/token")));
        let jira = "me@example.com:op://Work/Jira/section/key";
        assert_eq!(reference(jira), Some(("me@example.com:", "op://Work/Jira/section/key")));
        for plain in [
            "s3cret",
            "op://",
            "op://Work/Forge",
            "see op://Work/Forge/token",
            "op://a/b/c\n",
        ] {
            assert!(!refers(plain), "{plain}");
        }
    }

    #[test]
    fn what_was_read_is_kept_until_it_is_forgotten() {
        let vault = Vault::default();
        let once =
            |answer: Result<&str, &str>| vault.get("op://a/b/c", || answer.map(str::to_owned).map_err(str::to_owned));
        assert_eq!(once(Err("locked")), Err("locked".into()));
        assert_eq!(once(Ok("one")), Err("locked".into()));
        vault.forget();
        assert_eq!(once(Ok("one")), Ok("one".into()));
        assert_eq!(once(Ok("two")), Ok("one".into()));
    }
}
