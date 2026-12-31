use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;
use shed_ui_core::mention::{link, threads_in};
use shed_ui_core::{Offer, OfferKind, Thread, fmt};
use shed_ui_forge::{number, number_in, text, time};

use super::branch::spoken;
use crate::db::Held;
use crate::hub::Hub;
use crate::{Error, files};

const FRESH: Duration = Duration::from_mins(1);
const NAMED: &str = "This message names other conversations. Read a file when you need what was said there:";

/// The open pull requests of each repository, as last read.
pub type Pulls = Mutex<BTreeMap<PathBuf, (Instant, Vec<Value>)>>;

fn holds(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    query.to_lowercase().split_whitespace().all(|word| text.contains(word))
}

fn of_pull(pull: &Value) -> Offer {
    let (n, title) = (number(pull, "/number"), text(pull, "/title"));
    let name = format!("#{n} {title}");
    Offer {
        kind: OfferKind::Pull,
        text: link(&name, &text(pull, "/url")),
        about: text(pull, "/headRefName"),
        name,
    }
}

fn pick(mut pulls: Vec<Value>, linked: Option<u64>, query: &str) -> Vec<Offer> {
    let digits = !query.is_empty() && query.bytes().all(|b| b.is_ascii_digit());
    pulls.retain(|p| {
        let n = number(p, "/number");
        n.to_string().starts_with(query)
            || !digits && holds(&[text(p, "/title"), text(p, "/headRefName")].join(" "), query)
    });
    pulls.sort_by_key(|p| {
        let n = number(p, "/number");
        (
            Some(n) != linked,
            n.to_string() != query,
            std::cmp::Reverse(time(p, "/updatedAt")),
        )
    });
    pulls.iter().take(10).map(of_pull).collect()
}

impl Hub {
    pub(super) fn pulls_named(&self, place: &str, query: &str) -> Result<Vec<Offer>, Error> {
        let dir = self.checkout(place)?.path;
        let forge = self.forge_at(&dir)?;
        let read = || self.pulls.lock().unwrap_or_else(PoisonError::into_inner);
        let known = read().get(&dir).filter(|(at, _)| at.elapsed() < FRESH).cloned();
        let open = if let Some((_, open)) = known {
            open
        } else {
            let open = forge.pulls("open")?;
            read().insert(dir, (Instant::now(), open.clone()));
            open
        };
        let linked = self.world().thread(place).ok().and_then(|t| t.pull_request.clone());
        let found = pick(open, linked.as_deref().and_then(number_in), query);
        match query.parse() {
            Ok(n) if found.is_empty() => Ok(forge.pull(n).iter().map(of_pull).collect()),
            _ => Ok(found),
        }
    }

    pub(super) fn named(&self, place: &str, query: &str) -> Vec<Offer> {
        let paths = files::find(self.files_of(place).unwrap_or_default(), query);
        let mut out: Vec<Offer> = paths
            .into_iter()
            .take(6)
            .map(|path| Offer {
                kind: OfferKind::File,
                name: path.rsplit('/').next().unwrap_or(&path).to_owned(),
                text: format!("@{path}"),
                about: path,
            })
            .collect();
        let world = self.world();
        let project = |t: &Thread| {
            let of = t.project.as_ref().and_then(|id| world.project(id).ok());
            of.map_or_else(String::new, |p| p.name.clone())
        };
        let mut threads: Vec<&Thread> = world.threads.values().map(|l| &l.record.thread).collect();
        threads.retain(|t| t.id != place && t.parent.is_none() && !t.archived && holds(&t.title, query));
        threads.sort_by_key(|t| std::cmp::Reverse(t.updated));
        out.extend(threads.into_iter().take(4).map(|t| Offer {
            kind: OfferKind::Thread,
            name: t.title.clone(),
            about: project(t),
            text: t.link(),
        }));
        if query.is_empty() {
            return out;
        }
        let projects = world.projects.iter().filter(|p| !p.archived && holds(&p.name, query));
        out.extend(projects.take(3).map(|p| Offer {
            kind: OfferKind::Project,
            name: p.name.clone(),
            about: p.path.clone(),
            text: p.path.clone(),
        }));
        let words = query.replace(':', " ");
        let installed = world.agents.iter().filter(|a| a.installed);
        let models = installed.flat_map(|a| a.models.iter().map(move |m| (a, m)));
        let models =
            models.filter(|(a, m)| holds(&[&m.id, &m.name, &a.id, &a.name].map(String::as_str).join(" "), &words));
        out.extend(models.take(4).map(|(a, m)| Offer {
            kind: OfferKind::Model,
            name: m.name.clone(),
            about: a.name.clone(),
            text: format!("@{}:{}", m.id, a.id),
        }));
        out
    }

    pub(super) fn transcript(&self, id: &str) -> PathBuf {
        self.config.data.join("mentions").join(format!("{id}.md"))
    }

    /// Write a conversation to a file that an agent can read.
    pub fn written(&self, id: &str) -> Result<(Thread, PathBuf), Error> {
        let mut world = self.world();
        let thread = world.thread(id)?.clone();
        let items = world.fold(id)?.items.clone();
        drop(world);
        let said: Vec<String> = items
            .iter()
            .filter_map(|i| spoken(&i.body))
            .map(|(who, text)| format!("## {who}\n\n{text}\n"))
            .collect();
        let path = self.transcript(id);
        std::fs::create_dir_all(path.with_file_name(""))?;
        let whole = format!(
            "# {}\n\nFolder: {}\n\"Me\" is the person, \"You\" the agent of that conversation.\n\n{}",
            thread.title,
            thread.cwd,
            said.join("\n")
        );
        std::fs::write(&path, whole)?;
        Ok((thread, path))
    }

    pub(super) fn brief(&self, prompt: &Held) -> Result<Held, Error> {
        let mut lines = Vec::new();
        let named = if prompt.reports() {
            Vec::new()
        } else {
            threads_in(&prompt.text)
        };
        for id in named {
            if self.world().thread(&id).is_err() {
                continue;
            }
            let (thread, path) = self.written(&id)?;
            lines.push(format!("- {}: {}", fmt::title_from(&thread.title), path.display()));
        }
        let text = if lines.is_empty() {
            prompt.text.clone()
        } else {
            format!("{}\n\n{NAMED}\n{}", prompt.text, lines.join("\n"))
        };
        Ok(Held {
            right: prompt.right,
            ..Held::new(text, prompt.files.clone())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_pull_request_is_found_by_number_or_words_with_the_linked_one_first() {
        let pull = |n: u64, title: &str| json!({"number": n, "title": title, "url": format!("https://x.test/{n}")});
        let all = vec![pull(12, "Fix login"), pull(3, "Add 12 icons"), pull(120, "Docs")];
        let names = |query: &str| -> Vec<String> {
            let found = pick(all.clone(), Some(120), query);
            found.into_iter().map(|o| o.name).collect()
        };
        assert_eq!(names("12"), ["#120 Docs", "#12 Fix login"]);
        assert_eq!(names("log fix"), ["#12 Fix login"]);
        assert_eq!(names("").len(), 3);
        assert_eq!(
            pick(all.clone(), None, "3")[0].text,
            "[#3 Add 12 icons](https://x.test/3)"
        );
    }
}
