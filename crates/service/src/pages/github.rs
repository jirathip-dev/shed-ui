use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use shed_ui_core::{Action, Block, Glyph, Outcome, Row, Tone};
use shed_ui_forge::account::{Gh, Login, repository};

use super::{Args, Doors, done, pick};
use crate::hub::Hub;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("github", |hub, verb, args| hub.github_act(verb, args))],
};

const PICKS: &str = "github-accounts";

fn row(login: &Login) -> Block {
    let row = Row::new(Glyph::Person, &login.name);
    let row = if login.usual {
        row.about("GitHub account, used when nothing else is chosen")
    } else {
        row.about("GitHub account")
    };
    if login.good {
        row.tone(Tone::Good).into()
    } else {
        row.tone(Tone::Bad).tag("Sign in again", Tone::Bad).into()
    }
}

impl Hub {
    /// The GitHub command line with the accounts chosen for it.
    pub fn gh(&self) -> Gh {
        Gh {
            path: self.config.gh.clone(),
            picks: self.world().db.get(PICKS).ok().flatten().unwrap_or_default(),
        }
    }

    /// Add the key of the GitHub account chosen for a folder, unless the values have one.
    pub fn with_account(&self, mut values: BTreeMap<String, String>, dir: &Path) -> BTreeMap<String, String> {
        if ["GH_TOKEN", "GITHUB_TOKEN"].iter().any(|k| values.contains_key(*k)) {
            return values;
        }
        if let Some(key) = self.gh().key_in(dir) {
            values.insert("GH_TOKEN".into(), key);
        }
        values
    }

    pub(super) fn account_rows(&self, logins: &[Login]) -> Vec<Block> {
        let gh = self.gh();
        if logins.is_empty() {
            let row = Row::new(Glyph::Person, "GitHub account");
            let row = row.about("Run `gh auth login` in a terminal on this computer");
            return vec![row.tone(Tone::Bad).into()];
        }
        let mut out: Vec<Block> = logins.iter().map(row).collect();
        out.extend(gh.picks.iter().map(|(place, login)| {
            let known = logins.iter().any(|l| l.name == *login);
            let row = Row::new(Glyph::Folder, place).side(login);
            let row = if known {
                row.about("Uses this GitHub account")
            } else {
                row.about("This account is signed out, so the usual one is used")
                    .tone(Tone::Warn)
            };
            row.act(Action::new("Remove", "github.drop").arg("place", place)).into()
        }));
        out
    }

    pub(super) fn account_form(&self, logins: Vec<Login>) -> Option<Action> {
        if logins.len() < 2 {
            return None;
        }
        let folders: Vec<String> = self.world().projects.iter().map(|p| p.path.clone()).collect();
        let known: BTreeSet<String> = folders.iter().filter_map(|f| repository(Path::new(f))).collect();
        let owners: BTreeSet<&str> = known.iter().filter_map(|r| r.split_once('/')).map(|(o, _)| o).collect();
        let owners = owners.iter().map(|o| ((*o).to_owned(), format!("Everything of {o}")));
        let places: Vec<_> = owners.chain(known.iter().map(|r| (r.clone(), r.clone()))).collect();
        if places.is_empty() {
            return None;
        }
        let logins = logins.into_iter().map(|l| (l.name.clone(), l.name)).collect();
        let form = Action::new("Choose a GitHub account", "github.pick")
            .input(pick("place", "For", None, places, None))
            .input(pick("login", "Account", None, logins, None));
        Some(form)
    }

    pub(super) fn github_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let mut picks = self.gh().picks;
        let place = args.need("place")?.to_lowercase();
        match verb {
            "pick" => {
                let login = args.need("login")?;
                if !self.gh().logins().iter().any(|l| l.name == login) {
                    return fail("The GitHub command line is not signed in with that account");
                }
                picks.insert(place, login.to_owned());
            }
            "drop" => drop(picks.remove(&place)),
            _ => return super::unknown(),
        }
        self.world().db.set(PICKS, &picks)?;
        Ok(done("Saved. Agents and terminals started from now on use it too"))
    }
}
