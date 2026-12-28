use std::path::Path;

use shed_ui_core::linked::same_item;
use shed_ui_core::{Linked, Reply, Thread, Tie};
use shed_ui_forge::{number_in, text};

use crate::db::Record;
use crate::hub::Hub;
use crate::{Error, fail, now};

const RECENT: u64 = 14 * 86_400;

/// Whether a thread's work has to do with what is at `link`.
pub fn concerns(thread: &Thread, link: &str) -> bool {
    let own = thread.pull_request.as_deref().is_some_and(|l| same_item(l, link));
    !link.is_empty() && (own || thread.linked.iter().any(|l| l.is_at(link)))
}

fn site(link: &str) -> Result<Linked, Error> {
    let rest = link.strip_prefix("https://").or_else(|| link.strip_prefix("http://"));
    let Some(rest) = rest.filter(|r| !r.is_empty() && !r.contains(char::is_whitespace)) else {
        return fail("Give a number or a web address");
    };
    let short = rest.split(['?', '#']).next().unwrap_or(rest);
    Ok(Linked {
        link: link.to_owned(),
        title: short.trim_end_matches('/').to_owned(),
        ..Linked::default()
    })
}

impl Record {
    /// Note when its pull requests were merged, as far as they were seen open before.
    pub fn mark_merged(&mut self, was: &Thread, now: u64) {
        let thread = &mut self.thread;
        let of = |t: &Thread| (t.pull_request.clone(), t.pull_state.clone());
        if of(thread) == of(was) && thread.linked == was.linked {
            return;
        }
        let open = |link: &str| {
            was.pulls()
                .iter()
                .any(|p| same_item(&p.link, link) && p.state.as_deref() == Some("open"))
        };
        let known = |link: &str| {
            was.pulls()
                .iter()
                .find(|p| same_item(&p.link, link))
                .and_then(|p| p.merged)
        };
        let since = |link: &str, state: Option<&str>| {
            let merged = state == Some("merged");
            merged.then(|| known(link).or(open(link).then_some(now))).flatten()
        };
        let own = thread.pull_request.as_deref();
        thread.merged = own.and_then(|link| since(link, thread.pull_state.as_deref()));
        for linked in thread.linked.iter_mut().filter(|l| l.kind == Tie::Pull) {
            linked.merged = since(&linked.link, linked.state.as_deref());
        }
    }
}

impl Hub {
    fn read_place(&self, place: &str, given: &str) -> Result<Linked, Error> {
        let mut words = place.split('/');
        let mut word = || words.next().unwrap_or_default();
        let (kind, project, key) = (word(), word(), word());
        let (kind, found) = if kind == "pull" {
            let number = number_in(key).ok_or_else(|| Error("There is no such pull request".into()))?;
            let forge = self.forge_at(Path::new(&self.project_at(project)?.path))?;
            (Tie::Pull, forge.pull(number)?)
        } else {
            let (forge, number) = self.issue_of(project, key)?;
            (Tie::Issue, forge.issue(number)?)
        };
        let link = Some(text(&found, "/url")).filter(|l| !l.is_empty());
        Ok(Linked {
            link: link.unwrap_or_else(|| given.to_owned()),
            place: Some(format!(
                "{}/{project}/{key}",
                if kind == Tie::Pull { "pull" } else { "issue" }
            )),
            kind,
            title: text(&found, "/title"),
            state: Some(text(&found, "/state").to_lowercase()).filter(|s| !s.is_empty()),
            merged: None,
        })
    }

    fn read_said(&self, project: &str, said: &str) -> Result<Linked, Error> {
        let key = said.trim_start_matches(['#', '!']);
        if number_in(key).is_none() {
            return Err(crate::gone::no_issue(said, "Give a number or a web address"));
        }
        let pull = format!("pull/{project}/{key}");
        if said.starts_with('!') {
            return self.read_place(&pull, said);
        }
        match self.read_place(&format!("issue/{project}/{key}"), said) {
            Ok(found) => match self.place_of(&found.link) {
                Some(place) if place.starts_with("pull/") => self.read_place(&place, &found.link),
                _ => Ok(found),
            },
            Err(_) => self.read_place(&pull, said),
        }
    }

    /// Link a thread to what a number or an address names. Returns what it is.
    pub fn tie(&self, id: &str, said: &str) -> Result<Linked, Error> {
        let said = said.trim();
        let thread = self.world().thread(id)?.clone();
        let found = if said.contains("://") {
            match self.place_of(said) {
                Some(place) => self.read_place(&place, said)?,
                None => site(said)?,
            }
        } else {
            self.read_said(thread.project.as_deref().unwrap_or_default(), said)?
        };
        if concerns(&thread, &found.link) {
            return fail(format!("This thread is linked to {} already", found.called()));
        }
        self.edit(id, |r| r.thread.linked.push(found.clone()))?;
        Ok(found)
    }

    pub fn untie(&self, id: &str, link: &str) -> Result<Reply, Error> {
        self.edit(id, |r| r.thread.linked.retain(|l| !l.is_at(link)))
    }

    /// Learn how the pull requests and issues stand that recent threads are linked to.
    pub fn look_at_linked(&self) {
        let world = self.world();
        let threads = world.threads.values().map(|l| &l.record.thread);
        let old = |t: &Thread| now().saturating_sub(t.updated) >= RECENT;
        let all: Vec<(String, Linked)> = threads
            .filter(|t| !t.settled && !t.archived)
            .flat_map(|t| t.linked.iter().map(move |l| (t, l)))
            .filter(|(t, l)| !old(t) || (l.kind == Tie::Pull && l.open()))
            .map(|(t, l)| (t.id.clone(), l.clone()))
            .filter(|(_, l)| l.state.as_deref() != Some("merged"))
            .collect();
        drop(world);
        for (id, was) in all {
            let Some(Ok(new)) = was.place.as_ref().map(|p| self.read_place(p, &was.link)) else {
                continue;
            };
            if new != was {
                self.edit(&id, |r| {
                    if let Some(kept) = r.thread.linked.iter_mut().find(|l| l.link == was.link) {
                        *kept = new;
                    }
                })
                .ok();
            }
        }
    }
}
