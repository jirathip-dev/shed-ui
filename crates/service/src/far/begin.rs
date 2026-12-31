use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use reqwest::{StatusCode, Url};
use serde_json::{Value, json};
use shed_ui_core::call::{Picked, StartThread};
use shed_ui_core::fleet::ANY;
use shed_ui_core::place::{parted, within};
use shed_ui_core::{Access, Outcome, Reply, fmt};
use shed_ui_forge::{git, text};

use super::room::{Room, Weight, best};
use super::{Computer, Heard, SLOW, client, matching};
use crate::hub::Hub;
use crate::outside::{Level, MOST, SILENT};
use crate::{Error, fail};

const PATIENCE: Duration = Duration::from_secs(5);

fn unsure(name: &str) -> Error {
    Error(format!(
        "{name} cannot say whether this started there already. Look there, and start it again if it did not"
    ))
}

struct Goal {
    computer: Computer,
    project: Option<String>,
    repeats: bool,
}

fn repeats(told: &Value) -> bool {
    told.get("repeats") == Some(&Value::Bool(true))
}

fn far_project(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("far/")?.split_once('/')
}

fn aim(start: &StartThread) -> Option<&str> {
    let only = start.project.as_deref().and_then(far_project);
    only.map(|(computer, _)| computer).or(start.on.as_deref())
}

struct Needs {
    most: Level,

    there: Option<String>,
    tree: bool,
    repo: Option<String>,
    part: Option<String>,
    base: Option<String>,
    picked: Vec<Picked>,
}

impl Needs {
    fn project(&self, told: &Value) -> Option<String> {
        let all = told.get("projects").and_then(Value::as_array)?;
        let found = match &self.there {
            Some(id) => all.iter().find(|p| text(p, "/id") == *id),
            None => matching(all, self.repo.as_deref()?),
        }?;
        Some(within(&text(found, "/id"), self.part.as_deref()))
    }

    fn lacks(&self, told: &Value) -> Option<String> {
        let none = Vec::new();
        let agents = told.get("agents").and_then(Value::as_array).unwrap_or(&none);
        self.picked.iter().find_map(|picked| {
            let agent = agents.iter().find(|a| text(a, "/id") == picked.agent);
            let models = agent.and_then(|a| a.get("models")?.as_array());
            let has = |m: &String| models.is_some_and(|all| all.iter().any(|k| k.as_str() == Some(m)));
            match (agent, &picked.model) {
                (None, _) => Some(fmt::agent_name(&picked.agent)),
                (_, Some(model)) if !has(model) => Some(format!("the model {model}")),
                _ => None,
            }
        })
    }
}

impl Hub {
    fn needs(&self, start: &StartThread) -> Result<Needs, Error> {
        let first = Picked {
            agent: start.agent.clone(),
            model: start.model.clone(),
        };
        let mut needs = Needs {
            most: if start.access == Access::Full {
                Level::Full
            } else {
                Level::Ask
            },
            there: None,
            tree: false,
            repo: None,
            part: None,
            base: None,
            picked: std::iter::once(first).chain(start.also.clone()).collect(),
        };
        let Some(id) = &start.project else { return Ok(needs) };
        if let Some((_, there)) = far_project(id) {
            needs.tree = start.worktree || !start.also.is_empty();
            (needs.there, needs.base) = (Some(there.to_owned()), start.base.clone().filter(|_| needs.tree));
            return Ok(needs);
        }
        let (root, part) = parted(id);
        let whole = self.project_at(root)?;
        needs.repo = git::remote(Path::new(&whole.path));
        needs.part = part;
        if start.worktree || !start.also.is_empty() {
            let at = self.project_at(id)?.path;
            let named = start.base.as_deref().unwrap_or("HEAD");
            let found = git::tip(Path::new(&at), named);
            needs.base = Some(found.ok_or_else(|| Error(format!("There is no {named} to start a worktree from")))?);
        }
        Ok(needs)
    }

    fn known_elsewhere(&self, start: &StartThread, needs: &Needs) -> bool {
        let Some(at) = start.project.as_ref().and_then(|id| self.project_at(id).ok()) else {
            return false;
        };
        let at = Path::new(&at.path);
        match &needs.base {
            Some(commit) => git::pushed(at, commit),
            None => git::changed(at) == 0 && !git::ahead(at),
        }
    }

    fn roomiest(&self, start: &StartThread) -> Result<Option<Goal>, Error> {
        let (spread, needs) = (self.spread(), self.needs(start)?);
        let bound = start.beside.is_some() || start.repos.is_some();
        if !spread.on || bound || needs.repo.is_none() || !self.known_elsewhere(start, &needs) {
            return Ok(None);
        }
        let mut all = self.computers();
        all.retain(|c| c.level >= needs.most && spread.weight(&c.id) != Weight::Never);
        let told: Vec<(Computer, Value)> = std::thread::scope(|scope| {
            let ask = |c: Computer| {
                let most = needs.most;
                scope.spawn(move || c.about(most, PATIENCE).map(|told| (c, told)))
            };
            let asked: Vec<_> = all.into_iter().map(ask).collect();
            let answers = asked.into_iter().filter_map(|a| a.join().ok());
            answers.filter_map(Result::ok).collect()
        });
        let fits = told.into_iter().filter_map(|(computer, told)| {
            let project = needs.project(&told).filter(|_| needs.lacks(&told).is_none());
            let room: Room = serde_json::from_value(told.get("room")?.clone()).ok()?;
            let weight = spread.weight(&computer.id);
            let goal = Goal {
                computer,
                project: Some(project?),
                repeats: repeats(&told),
            };
            Some((Some(goal), room, weight))
        });
        let own = (None, self.room(), spread.weight(""));
        Ok(best(std::iter::once(own).chain(fits)).flatten())
    }

    fn chosen(&self, start: &StartThread, wanted: &str) -> Result<Goal, Error> {
        let (computer, needs) = (self.computer(wanted)?, self.needs(start)?);
        let name = &computer.name;
        if computer.level < needs.most {
            return fail(format!("The link to {name} only allows threads that ask first"));
        }
        if start.project.is_some() && needs.repo.is_none() && needs.there.is_none() {
            return fail(format!(
                "This project has no remote repository, so {name} cannot have it"
            ));
        }
        if needs.base.is_some() && needs.there.is_none() && !self.known_elsewhere(start, &needs) {
            return fail(format!(
                "{name} cannot get commits that were not pushed. Push the branch first"
            ));
        }
        let told = computer.about(needs.most, SLOW)?;
        if let Some(lacking) = needs.lacks(&told) {
            return fail(format!("{name} does not have {lacking}"));
        }
        let project = needs.project(&told);
        if start.project.is_some() && project.is_none() {
            return fail(format!(
                "{name} does not have this project. Add it on its page, under Settings, Machines"
            ));
        }
        let repeats = repeats(&told);
        Ok(Goal {
            computer,
            project,
            repeats,
        })
    }

    fn still_open(&self, wanted: &str, once: Option<&str>, why: Error) -> Error {
        if !once.is_some_and(|once| self.was_sent(once)) {
            return why;
        }
        let Ok(there) = self.computer(wanted) else {
            return unsure("That computer");
        };
        match there.about(Level::Read, PATIENCE) {
            Err(e) if e.0.contains(SILENT) => Error::open(&why.0),
            _ => unsure(&there.name),
        }
    }

    fn send_out(&self, start: &StartThread, goal: &Goal, once: Option<&str>) -> Result<String, Error> {
        let needs = self.needs(start)?;
        let computer = &goal.computer;
        let earlier = once.is_some_and(|once| self.was_sent(once));
        let mut new = Vec::new();
        for (index, picked) in needs.picked.iter().enumerate() {
            let same = picked.agent == start.agent;
            let named = once.map(|once| format!("{once} and {index}"));
            if let Some(name) = &named
                && self.tried(name, goal.repeats)?
            {
                return Err(unsure(&computer.name));
            }
            let open = (earlier || index > 0) && once.is_some() && goal.repeats;
            let no = |why: Error| match index {
                _ if open && why.0.contains(SILENT) => Error::open(&why.0),
                0 => why,
                _ => Error(format!("Only {index} of them started. {}", why.0)),
            };
            let files: Result<Vec<String>, Error> = start.files.iter().map(|f| self.lend(computer, f)).collect();
            let files = files.map_err(|why| if open { Error::open(&why.0) } else { no(why) })?;
            let given = json!({
                "project": goal.project.as_deref().unwrap_or_default(), "prompt": start.text,
                "agent": picked.agent, "model": picked.model.as_deref().unwrap_or_default(), "files": files,
                "effort": start.effort.as_deref().filter(|_| same).unwrap_or_default(),
                "mode": start.mode.as_deref().filter(|_| same).unwrap_or_default(),
                "worktree": needs.base.is_some() || needs.tree,
                "base": needs.base.as_deref().unwrap_or_default(), "repos": start.repos,
                "group": start.group.as_deref().unwrap_or_default(),
                "once": named,
                "access": if start.access == Access::Full { "full" } else { "ask" },
            });
            match computer.begin_by_hand(needs.most, "thread_start", &given) {
                Ok(told) => {
                    let thread = text(&told.map_err(no)?, "/structuredContent/thread");
                    self.told_there(computer, &thread, Heard::Works(&start.text));
                    new.push(thread);
                }
                Err(lost) if goal.repeats && once.is_some() => return Err(Error::open(&lost.0)),
                Err(_) => return Err(unsure(&computer.name)),
            }
        }
        Ok(new.into_iter().next().unwrap_or_default())
    }

    fn lend(&self, computer: &Computer, upload: &str) -> Result<String, Error> {
        computer.hand(fmt::upload_name(upload), self.read_upload(upload)?)
    }

    /// The same start with the computer in it that it is meant for, so that it goes to no other one when it is repeated.
    pub fn pinned(&self, start: StartThread) -> Result<StartThread, Error> {
        let on = match aim(&start) {
            None => None,
            Some(ANY) => self.roomiest(&start)?.map(|goal| goal.computer.id),
            Some(wanted) => Some(self.computer(wanted)?.id),
        };
        Ok(StartThread { on, ..start })
    }

    /// Start a thread on the computer it is meant for; none when that is this one.
    pub fn start_far(self: &Arc<Self>, start: &StartThread, once: Option<&str>) -> Result<Option<Reply>, Error> {
        let goal = match aim(start) {
            None => None,
            Some(ANY) => self.roomiest(start)?,
            Some(wanted) => Some(
                self.chosen(start, wanted)
                    .map_err(|why| self.still_open(wanted, once, why))?,
            ),
        };
        let Some(goal) = goal else { return Ok(None) };
        if start.text.trim().is_empty() && start.files.is_empty() {
            return fail("Write a message first");
        }
        let thread = self.send_out(start, &goal, once)?;
        let outcome = Outcome {
            text: Some(format!("Started on {}", goal.computer.name)),
            place: Some(format!("far/{}/{thread}", goal.computer.id)),
            ..Outcome::default()
        };
        Ok(Some(Reply::Outcome { outcome }))
    }
}

impl Computer {
    fn about(&self, most: Level, limit: Duration) -> Result<Value, Error> {
        let told = self.call_within(limit, most, "threads", &json!({"room": true}))?;
        Ok(told.get("structuredContent").cloned().unwrap_or_default())
    }

    fn hand(&self, name: &str, bytes: Vec<u8>) -> Result<String, Error> {
        let mut to = Url::parse(&format!("{}/outside/file", self.url)).map_err(|e| Error(e.to_string()))?;
        if let Ok(mut path) = to.path_segments_mut() {
            path.push(name);
        }
        let sent = client(SLOW)?.post(to).bearer_auth(&self.token);
        let answer = sent.header(MOST, self.level.id()).body(bytes).send();
        let answer = answer.map_err(|_| Error(format!("{} does not answer", self.name)))?;
        let status = answer.status();
        let said = answer.text().unwrap_or_default();
        match status {
            StatusCode::OK => Ok(said),
            StatusCode::NOT_FOUND => fail(format!("{} has an older shed-ui. Update it first", self.name)),
            _ => fail(format!("{} did not take {name}. {said}", self.name)),
        }
    }
}
