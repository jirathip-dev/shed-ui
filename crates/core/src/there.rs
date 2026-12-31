use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::fleet::HERE;
use crate::model::{Project, Snapshot, Thread};
use crate::needs::Raised;
use crate::{Named, Warning};

const OWN: &str = "machine/";

/// Where a thread is that runs on a linked computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Elsewhere {
    /// The id of that computer.
    pub computer: String,
    pub name: String,
    /// What shows the conversation.
    pub page: String,
    /// Since when that computer does not answer. The thread is as it was known last then.
    pub asleep: Option<u64>,
    /// Whether it may be written to, stopped and settled from here.
    pub may: bool,
    /// Whether its questions may be answered from here.
    pub answers: bool,
    /// Whether it is the control thread there, which nobody can settle.
    pub stays: bool,
}

/// How a linked computer stands: it answers, does not, has a shed-ui too old to tell of its threads, or does not know the link any more.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contact {
    #[default]
    Online,
    Asleep,
    Old,
    Ended,
}

/// A linked computer with the threads that are open there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct There {
    pub id: String,
    pub name: String,
    pub contact: Contact,
    /// When it answered last.
    pub since: u64,
    pub threads: Vec<Thread>,
    /// Its projects. One that is here too has the id it has here.
    pub projects: Vec<Named>,
    /// How many more threads are open there.
    pub more: u32,
}

/// Which computers a list shows. One of them is named by its id in [`Computers`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    #[default]
    Here,
    All,
    Only {
        computer: String,
    },
}

/// The colour of the dot of a computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Light {
    #[default]
    Good,
    Trouble,
    Off,
}

/// A computer, as the line above the list and its sheet show it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub light: Light,
    /// Such as `online`, or what is wrong.
    pub words: String,
    /// Since when it is asleep.
    pub since: Option<u64>,
    /// How many threads work there.
    pub works: u32,
    /// How many threads there need the person.
    pub needs: u32,
    pub page: String,
}

/// This computer and the linked ones. Empty when none is linked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Computers {
    pub all: Vec<Station>,
    /// Such as `3 of 4 online`, for when the names do not fit.
    pub short: String,
    /// The worst of their lights.
    pub light: Light,
    /// The same for somebody who does not see the dots.
    pub spoken: String,
}

impl There {
    /// Take what is new of it: how it stands, the threads that changed and the ones that went.
    pub fn take(&mut self, new: Self, gone: &[String]) {
        let mut threads = std::mem::take(&mut self.threads);
        threads.retain(|t| !gone.contains(&t.id));
        for thread in new.threads {
            match threads.iter_mut().find(|t| t.id == thread.id) {
                Some(have) => *have = thread,
                None => threads.push(thread),
            }
        }
        *self = Self { threads, ..new };
        self.tie();
    }

    /// Say on each thread how its computer stands.
    pub fn tie(&mut self) {
        let asleep = (self.contact != Contact::Online).then_some(self.since);
        for place in self.threads.iter_mut().filter_map(|t| t.elsewhere.as_mut()) {
            place.name.clone_from(&self.name);
            place.asleep = asleep;
        }
    }

    fn page(&self) -> String {
        format!("computer/{}", self.id)
    }
}

impl Reach {
    fn takes(&self, computer: &str) -> bool {
        match self {
            Self::Here => computer == HERE,
            Self::All => true,
            Self::Only { computer: only } => only == computer,
        }
    }
}

pub(crate) struct View<'a> {
    pub threads: Vec<&'a Thread>,
    pub calls: Raised<'a>,
    pub projects: Vec<Project>,
}

/// The pages of the threads elsewhere that work for one of these and are listed with it.
pub fn helped<'a>(threads: impl IntoIterator<Item = &'a Thread>) -> BTreeSet<String> {
    let above = threads.into_iter().filter(|t| !t.archived);
    let own = above.flat_map(|t| &t.helpers);
    own.filter_map(|h| Some(format!("far/{}/{}", h.computer, h.thread.as_ref()?)))
        .collect()
}

impl<'a> View<'a> {
    pub fn new(snapshot: &'a Snapshot, reach: &Reach) -> Self {
        let far: Vec<&There> = snapshot.there.iter().filter(|t| reach.takes(&t.id)).collect();
        let mut threads: Vec<&Thread> = Vec::new();
        let mut projects = Vec::new();
        if reach.takes(HERE) {
            threads.extend(&snapshot.threads);
            projects.clone_from(&snapshot.projects);
        }
        let known = |all: &[Project], id: &str| all.iter().any(|p| p.id == id);
        for project in far.iter().flat_map(|t| &t.projects) {
            if !known(&projects, &project.id) {
                let own = snapshot.projects.iter().find(|p| p.id == project.id);
                projects.push(own.cloned().unwrap_or_else(|| Project {
                    id: project.id.clone(),
                    name: project.name.clone(),
                    ..Project::default()
                }));
            }
        }
        let mut moved = BTreeSet::new();
        if !far.is_empty() {
            let within = helped(&snapshot.threads);
            let far = far.iter().flat_map(|t| &t.threads);
            let far: Vec<&Thread> = far.filter(|t| !within.contains(&t.id)).collect();
            let there: BTreeSet<&str> = far.iter().map(|t| t.id.as_str()).collect();
            let gone = |t: &&&Thread| t.moved.as_ref().is_some_and(|m| there.contains(m.place.as_str()));
            moved = threads.iter().filter(gone).map(|t| t.id.as_str()).collect();
            threads.extend(far);
        }
        let calls = Raised::new(&threads).without(moved);
        Self {
            threads,
            calls,
            projects,
        }
    }
}

fn many(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn wrong<'a>(page: &str, warnings: &'a [Warning]) -> Option<&'a Warning> {
    warnings.iter().find(|w| w.place == page)
}

fn counted(snapshot: &Snapshot, id: &str) -> (u32, u32) {
    let reach = Reach::Only {
        computer: id.to_owned(),
    };
    let view = View::new(snapshot, &reach);
    let shown = view.threads.iter().filter(|t| !t.archived && t.parent.is_none());
    let works = shown.filter(|t| view.calls.row(t).works()).count();
    (many(works), view.calls.need_you().count)
}

impl Light {
    fn worst(all: impl Iterator<Item = Self>) -> Self {
        all.max_by_key(|light| match light {
            Self::Good => 0,
            Self::Off => 1,
            Self::Trouble => 2,
        })
        .unwrap_or_default()
    }
}

impl Station {
    /// What goes on there, in a few words. `since` is how the app writes [`Self::since`].
    #[must_use]
    pub fn about(&self, since: Option<&str>) -> String {
        if let Some(since) = since {
            return format!("{} {since}", self.words);
        }
        let works = (self.works > 0).then(|| format!("{} at work", self.works));
        let needs = match self.needs {
            0 => None,
            1 => Some("1 needs you".to_owned()),
            n => Some(format!("{n} need you")),
        };
        let quiet = self.light != Light::Good || (works.is_none() && needs.is_none());
        let parts = [quiet.then(|| self.words.clone()), needs, works];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }
}

impl Computers {
    /// How this computer and the linked ones stand.
    #[must_use]
    pub fn of(snapshot: &Snapshot) -> Self {
        if snapshot.there.is_empty() {
            return Self::default();
        }
        let spot = |id: &str, name: &str, page: String| {
            let trouble = wrong(&page, &snapshot.warnings);
            let (works, needs) = counted(snapshot, id);
            Station {
                id: id.to_owned(),
                name: name.to_owned(),
                light: if trouble.is_some() { Light::Trouble } else { Light::Good },
                words: trouble.map_or_else(|| "online".to_owned(), |w| w.text.clone()),
                since: None,
                works,
                needs,
                page,
            }
        };
        let far = |there: &There| {
            let spot = spot(&there.id, &there.name, there.page());
            let as_it_is = |light, words: &str, since| Station {
                light,
                words: words.to_owned(),
                since,
                ..spot.clone()
            };
            match there.contact {
                Contact::Online => spot,
                Contact::Asleep => as_it_is(Light::Off, "asleep", Some(there.since)),
                Contact::Old => as_it_is(Light::Trouble, "needs a newer shed-ui to show its threads", None),
                Contact::Ended => as_it_is(Light::Trouble, "has to be linked again", None),
            }
        };
        let own = spot(HERE, &snapshot.host, OWN.to_owned());
        let all: Vec<Station> = std::iter::once(own).chain(snapshot.there.iter().map(far)).collect();
        let online = 1 + snapshot.there.iter().filter(|t| t.contact == Contact::Online).count();
        let said: Vec<String> = all.iter().map(|s| format!("{}: {}", s.name, s.words)).collect();
        Self {
            short: format!("{online} of {} online", all.len()),
            light: Light::worst(all.iter().map(|s| s.light)),
            spoken: said.join(". "),
            all,
        }
    }
}

impl Snapshot {
    /// What the thread list leaves out on the computers it shows.
    #[must_use]
    pub fn more_threads(&self, reach: &Reach) -> Option<String> {
        let lists = |t: &&There| matches!(t.contact, Contact::Online | Contact::Asleep);
        let missing = self.there.iter().filter(lists);
        let missing = missing.filter(|t| t.more > 0 && reach.takes(&t.id));
        let mut count = 0_u64;
        let mut names = Vec::new();
        for there in missing {
            count += u64::from(there.more);
            names.push(there.name.as_str());
        }
        let place = match names.as_slice() {
            [] => return None,
            [one] => (*one).to_owned(),
            [one, two] => format!("{one} and {two}"),
            many => format!("{} computers", many.len()),
        };
        Some(if count == 1 {
            format!("1 more thread on {place} is not shown")
        } else {
            format!("{count} more threads on {place} are not shown")
        })
    }

    /// The projects of these computers. One that is on several is there once.
    #[must_use]
    pub fn projects_of(&self, reach: &Reach) -> Vec<Project> {
        View::new(self, reach).projects
    }

    /// The projects to choose from on these computers. Of several with one name, each on another computer says which.
    #[must_use]
    pub fn project_choices(&self, reach: &Reach) -> Vec<Named> {
        let mut all = self.projects_of(reach);
        all.retain(|p| !p.archived);
        let place = |id: &str| {
            let own = self.projects.iter().any(|p| p.id == id);
            let has = |t: &&There| reach.takes(&t.id) && t.projects.iter().any(|p| p.id == id);
            self.there.iter().find(has).filter(|_| !own)
        };
        let choice = |p: &Project| Named {
            id: p.id.clone(),
            name: match place(&p.id) {
                Some(there) if all.iter().any(|o| o.name == p.name && o.id != p.id) => {
                    format!("{} on {}", p.name, there.name)
                }
                _ => p.name.clone(),
            },
        };
        all.iter().map(choice).collect()
    }

    /// The computers that have a project and may start a thread in it, this one first. The ids are the ones a new thread is told.
    #[must_use]
    pub fn places(&self, project: &str) -> Vec<Named> {
        let own = self.projects.iter().any(|p| p.id == project).then(|| Named {
            id: HERE.to_owned(),
            name: self.host.clone(),
        });
        let has = |c: &&Named| {
            let there = self.there.iter().find(|t| t.id == c.id);
            there.is_some_and(|t| t.contact == Contact::Online && t.projects.iter().any(|p| p.id == project))
        };
        own.into_iter()
            .chain(self.fleet.computers.iter().filter(has).cloned())
            .collect()
    }
}

#[cfg(test)]
mod tests;
