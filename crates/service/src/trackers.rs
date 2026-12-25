use serde::{Deserialize, Serialize};
use serde_json::Value;
use shed_ui_core::place::parted;
use shed_ui_core::{Project, web::escaped};
use shed_ui_forge::track::{Remark, Track, Tracker, is_key};
use shed_ui_forge::{Forge, Step, Words, number_in, text};

use crate::hub::Hub;
use crate::{Error, fail};

/// A team or project of a tracker whose issues belong to a project here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bound {
    pub project: String,
    pub tracker: String,
    pub group: String,
}

/// Where one issue is.
pub enum Issue {
    Site(Box<dyn Forge>, u64),
    Tracked(Box<dyn Track>, String),
}

impl Issue {
    pub fn site(&self) -> &'static str {
        match self {
            Self::Site(forge, _) => forge.name(),
            Self::Tracked(track, _) => track.name(),
        }
    }

    /// How people write it.
    pub fn called(&self) -> String {
        match self {
            Self::Site(_, number) => format!("#{number}"),
            Self::Tracked(_, key) => key.clone(),
        }
    }

    pub fn read(&self) -> Result<Value, Error> {
        Ok(match self {
            Self::Site(forge, number) => forge.issue(*number)?,
            Self::Tracked(track, key) => track.issue(key)?,
        })
    }

    pub fn say(&self, text: &str, open: bool) -> Result<(), Error> {
        let said = match self {
            Self::Site(forge, number) => forge.tend(*number, Step::Comment(text)),
            Self::Tracked(track, key) => track.say(key, Remark { text, open }),
        };
        said.map_err(Error::from)
    }

    pub fn edit(&self, words: Words<'_>) -> Result<(), Error> {
        let done = match self {
            Self::Site(forge, number) => forge.tend(*number, Step::Edit(words)),
            Self::Tracked(track, key) => track.edit(key, words),
        };
        done.map_err(Error::from)
    }

    /// Close it, open it again, or move it to a state by its id or name.
    pub fn go(&self, state: &str) -> Result<(), Error> {
        match self {
            Self::Site(forge, number) => match state {
                "close" => Ok(forge.tend(*number, Step::Close)?),
                "reopen" => Ok(forge.tend(*number, Step::Reopen)?),
                _ => fail("An issue here is only closed or opened again"),
            },
            Self::Tracked(track, key) => {
                let known = track.issue(key)?;
                let moves = shed_ui_forge::many(&known, "/moves");
                let is = |m: &&Value| text(m, "/id") == state || text(m, "/name").eq_ignore_ascii_case(state);
                let Some(to) = moves.iter().find(is) else {
                    let names: Vec<String> = moves.iter().map(|m| text(m, "/name")).collect();
                    return fail(format!("{key} can go to: {}", names.join(", ")));
                };
                Ok(track.go(key, &text(to, "/id"))?)
            }
        }
    }
}

impl Hub {
    pub fn trackers(&self) -> Vec<Tracker> {
        self.world().db.get("trackers").ok().flatten().unwrap_or_default()
    }

    pub fn bound(&self) -> Vec<Bound> {
        self.world().db.get("bound").ok().flatten().unwrap_or_default()
    }

    fn tracker(&self, id: &str) -> Result<Box<dyn Track>, Error> {
        let known = self.trackers().into_iter().find(|t| t.id == id);
        self.open_tracker(known.ok_or_else(|| Error("That tracker is gone".into()))?)
    }

    pub fn open_tracker(&self, tracker: Tracker) -> Result<Box<dyn Track>, Error> {
        let token = self.opened(&tracker.token)?;
        let known = Tracker { token, ..tracker }.open();
        known.ok_or_else(|| Error("The service does not know that kind of tracker".into()))
    }

    /// The trackers of a project, with the group of each.
    pub fn tracked(&self, project: &str) -> Vec<(Box<dyn Track>, String)> {
        let project = parted(project).0;
        let mine = self.bound().into_iter().filter(|b| b.project == project);
        mine.filter_map(|b| Some((self.tracker(&b.tracker).ok()?, b.group)))
            .collect()
    }

    /// Ask every followed group of every project for its issues.
    pub fn ask_trackers(&self, kind: &str) -> Vec<(Project, Result<Vec<Value>, Error>)> {
        let projects = self.world().projects.clone();
        let of = |b: Bound| {
            let project = projects.iter().find(|p| p.id == b.project)?.clone();
            Some((project, self.tracker(&b.tracker).ok()?, b.group))
        };
        std::thread::scope(|scope| {
            let asked: Vec<_> = self
                .bound()
                .into_iter()
                .filter_map(of)
                .map(|(p, track, group)| (p, scope.spawn(move || track.issues(&group, kind))))
                .collect();
            let said = asked.into_iter().map(|(p, work)| match work.join() {
                Ok(said) => (p, said.map_err(Error::from)),
                Err(_) => (p, fail("The tracker did not answer")),
            });
            said.collect()
        })
    }

    fn keyed(&self, project: &str, key: &str) -> Result<Issue, Error> {
        let group = key.rsplit_once('-').map_or("", |(group, _)| group);
        let mine = self.tracked(project).into_iter();
        match mine.into_iter().find(|(_, g)| g.eq_ignore_ascii_case(group)) {
            Some((track, _)) => Ok(Issue::Tracked(track, key.to_ascii_uppercase())),
            None => fail(format!(
                "This project does not follow {group}. Connect it under Settings, Source control"
            )),
        }
    }

    /// The issue a number, a key or a link names.
    pub fn issue_of(&self, project: &str, said: &str) -> Result<Issue, Error> {
        let said = said.trim();
        if is_key(said) {
            return self.keyed(project, said);
        }
        if said.contains("://") {
            let known = |t: Tracker| {
                let key = t.key_in(said)?;
                Some(Issue::Tracked(self.open_tracker(t).ok()?, key))
            };
            if let Some(found) = self.trackers().into_iter().find_map(known) {
                return Ok(found);
            }
        }
        let number = number_in(said.trim_start_matches('#'));
        let number = number.ok_or_else(|| Error("There is no such issue".into()))?;
        let forge = self.forge_at(std::path::Path::new(&self.project_at(project)?.path))?;
        if said.contains("://") && text(&forge.issue(number)?, "/url").trim_end_matches('/') != said {
            return fail("That issue belongs to another project");
        }
        Ok(Issue::Site(forge, number))
    }

    /// Make an issue on the project's site, or in one of its groups. Returns how it is called.
    pub fn new_issue(&self, project: &str, group: &str, title: &str, body: &str) -> Result<String, Error> {
        if group.is_empty() {
            let forge = self.forge_at(std::path::Path::new(&self.project_at(project)?.path))?;
            return Ok(forge.report(title, body)?.to_string());
        }
        let mut mine = self.tracked(project).into_iter();
        let Some((track, group)) = mine.find(|(_, g)| g.eq_ignore_ascii_case(group)) else {
            return fail(format!("This project does not follow {}", escaped(group)));
        };
        Ok(track.report(&group, title, body)?)
    }
}
