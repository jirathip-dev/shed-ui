use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{git, many, text, yes};

const HOST: &str = "github.com";

/// The GitHub command line, and which of its accounts is for what.
#[derive(Debug, Clone, Default)]
pub struct Gh {
    pub path: PathBuf,
    /// An account for an owner, `team`, or for one repository, `team/app`.
    pub picks: BTreeMap<String, String>,
}

/// One of the accounts that the GitHub command line is signed in with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    pub name: String,
    /// The one it uses when nothing else is said.
    pub usual: bool,
    pub good: bool,
}

/// The owner and name of the GitHub repository that a folder's origin names.
#[must_use]
pub fn repository(dir: &Path) -> Option<String> {
    let address = git::remote(dir)?;
    if !super::on_github(&address) {
        return None;
    }
    let place = super::place(&address);
    let mut words = place.rsplit('/');
    let (name, owner) = (words.next()?, words.next()?);
    Some(format!("{owner}/{name}").to_lowercase())
}

impl Gh {
    /// The accounts it is signed in with, asked from GitHub.
    #[must_use]
    pub fn logins(&self) -> Vec<Login> {
        let home = std::env::var("HOME").unwrap_or_default();
        let program = self.path.display().to_string();
        let asked = git::run(Path::new(&home), &program, &["auth", "status", "--json", "hosts"]);
        let said = asked.map_or_default(|(_, out, _)| out);
        let said: Value = serde_json::from_str(&said).unwrap_or_default();
        let login = |v: &Value| Login {
            name: text(v, "/login"),
            usual: yes(v, "/active"),
            good: text(v, "/state") == "success",
        };
        let all = many(&said, &format!("/hosts/{HOST}")).iter().map(login);
        all.filter(|l| !l.name.is_empty()).collect()
    }

    fn picked(&self, repository: &str) -> Option<&String> {
        let whole = repository.to_lowercase();
        let owner = whole.split_once('/').map_or("", |(owner, _)| owner);
        [whole.as_str(), owner].iter().find_map(|k| self.picks.get(*k))
    }

    /// The key of the account chosen for a repository; none when the usual one is meant or the chosen one is signed out.
    #[must_use]
    pub fn key_for(&self, repository: &str) -> Option<String> {
        let login = self.picked(repository)?;
        let home = std::env::var("HOME").unwrap_or_default();
        let program = self.path.display().to_string();
        let args = ["auth", "token", "--hostname", HOST, "--user", login];
        let (ok, out, _) = git::run(Path::new(&home), &program, &args).ok()?;
        Some(out.trim().to_owned()).filter(|t| ok && !t.is_empty())
    }

    /// The key for the repository that a folder's origin names.
    #[must_use]
    pub fn key_in(&self, dir: &Path) -> Option<String> {
        if self.picks.is_empty() {
            return None;
        }
        self.key_for(&repository(dir)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repositorys_own_account_goes_before_its_owners() {
        let picks = [("team", "work"), ("team/open", "home")];
        let picks = picks.map(|(k, v)| (k.to_owned(), v.to_owned())).into();
        let gh = Gh { picks, ..Gh::default() };
        let picked = |at: &str| gh.picked(at).map(String::as_str);
        assert_eq!(picked("Team/App"), Some("work"));
        assert_eq!(picked("team/open"), Some("home"));
        assert_eq!(picked("other/app"), None);
        assert_eq!(picked("app"), None);
    }
}
