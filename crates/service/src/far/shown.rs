use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shed_ui_core::needs::Raised;
use shed_ui_core::{Event, Linked, Project, Runs, Status, Thread, WorkedIn};
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;

use super::asked;
use crate::auth::hash;
use crate::hub::{Hub, Live, World};
use crate::now;
use crate::outside::Outsider;

/// How long a question for the list may wait for something new, in seconds.
pub const PATIENCE: u64 = 50;
const TOGETHER: Duration = Duration::from_secs(1);
const MOST: usize = 200;
const LARGE: usize = 1 << 20;
const FRESH: u64 = 10 * 60;

/// What a computer asks that shows the threads here in its own list.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Want {
    /// How many seconds to wait for something new.
    pub wait: u64,
    /// The mark of each thread as it knows it.
    pub known: BTreeMap<String, String>,
    /// The mark of the projects and phones as it knows them.
    pub about: String,
    /// Threads that it started here and that need the person: which phones hear of that from here?
    pub of: Vec<String>,
}

/// A thread for the list of another computer, and what may be done to it from there.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Line {
    pub id: String,
    /// Is another one when anything in here is.
    pub mark: String,
    pub may: bool,
    pub answers: bool,
    #[serde(default)]
    pub stays: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asking: Option<u64>,
    pub thread: Value,
}

/// A project here, by the repository it comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub repo: Option<String>,
}

/// What seldom changes: the projects, without a repository that is only a folder of this computer, and the phones that this computer alerts itself.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct About {
    pub mark: String,
    pub projects: Vec<Place>,
    pub phones: Vec<String>,
    /// Whether what the person does there counts here like their own hand.
    #[serde(default)]
    pub hand: bool,
}

/// What is new here for the list of another computer.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sheet {
    /// The time here, since the clocks of two computers differ.
    pub now: u64,
    pub lines: Vec<Line>,
    pub gone: Vec<String>,
    pub more: u32,
    pub about: Option<About>,
    /// The marks of the phones that hear from here of all the threads that were asked for.
    pub told: Vec<String>,
}

/// The repositories of folders, which are not looked up each time.
#[derive(Default)]
pub struct Repos(Mutex<BTreeMap<String, (u64, Option<String>)>>);

impl Repos {
    /// The repository a folder comes from, as it was at most ten minutes ago. None when that is only another folder, which is no business of another computer.
    pub fn of(&self, folder: &str) -> Option<String> {
        let kept = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, repo)) = kept().get(folder).filter(|(at, _)| now() < at + FRESH) {
            return repo.clone();
        }
        let address = shed_ui_forge::git::remote(Path::new(folder));
        let repo = address
            .filter(|a| shed_ui_forge::is_elsewhere(a))
            .map(|a| shed_ui_forge::place_with_port(&a).to_lowercase());
        kept().insert(folder.to_owned(), (now(), repo.clone()));
        repo
    }
}

fn mark(of: &impl Serialize) -> String {
    let mut mark = hash(&serde_json::to_string(of).unwrap_or_default());
    mark.truncate(16);
    mark
}

fn named(repo: WorkedIn, projects: &[Project]) -> WorkedIn {
    let own = projects.iter().find(|p| !repo.path.is_empty() && p.path == repo.path);
    WorkedIn {
        name: own.map_or(repo.name, |p| p.name.clone()),
        path: String::new(),
    }
}

fn reason(thread: &Thread, of: Status) -> Option<String> {
    let why = thread.why.as_ref().filter(|_| thread.status == of);
    why.map(|why| why.text.clone())
}

fn unnamed(mut runs: Runs) -> Runs {
    if !runs.what.is_empty() {
        runs.what = "a command".into();
    }
    runs
}

fn short(thread: Thread, projects: &[Project]) -> Thread {
    let (asks, fails) = (reason(&thread, Status::Approval), reason(&thread, Status::Failed));
    let busy = matches!(thread.status, Status::Working | Status::Starting);
    let since = thread.working_since.filter(|_| busy);
    Thread {
        updated: since.unwrap_or(thread.updated),
        id: thread.id,
        project: thread.project,
        title: thread.title,
        agent: thread.agent,
        model: thread.model,
        access: thread.access,
        branch: thread.branch,
        worktree: thread.worktree,
        status: thread.status,
        created: thread.created,
        working_since: thread.working_since,
        unread: thread.unread,
        error: thread.error.or(fails),
        asks: thread.asks.or(asks),
        pull_request: thread.pull_request,
        pull_state: thread.pull_state,
        pull_repo: thread.pull_repo,
        watched: thread.watched,
        linked: thread.linked.into_iter().map(|l| Linked { place: None, ..l }).collect(),
        agents: thread.agents,
        snoozed: thread.snoozed,
        unsent: thread.unsent,
        rank: thread.rank,
        limit: thread.limit,
        runs: thread.runs.map(unnamed),
        stood: thread.stood,
        finished: thread.finished,
        merged: thread.merged,
        cloud: thread.cloud,
        repos: thread.repos.into_iter().map(|r| named(r, projects)).collect(),
        ..Thread::default()
    }
}

impl World {
    fn lines(&self, who: &Outsider) -> (Vec<Line>, usize) {
        let threads: Vec<&Thread> = self.threads.values().map(|l| &l.record.thread).collect();
        let calls = Raised::new(&threads);
        let listed = threads
            .into_iter()
            .filter(|t| !t.archived && t.parent.is_none() && t.moved.is_none());
        let mut open: Vec<Thread> = listed.map(|t| calls.raise(t)).collect();
        open.retain(|t| !t.settled || t.status == Status::Approval);
        open.sort_by_key(|t| (t.status != Status::Approval, std::cmp::Reverse(t.updated)));
        let more = open.len().saturating_sub(MOST);
        open.truncate(MOST);
        let line = |thread: Thread| {
            let may = who.may_change(self, &thread.id);
            let stays = thread.control;
            let mut thread = short(thread, &self.projects);
            thread.unread &= may;
            let asking = self
                .threads
                .get(&thread.id)
                .filter(|live| live.record.thread.status == Status::Approval)
                .and_then(Live::waiting)
                .map(|card| card.asking)
                .filter(|n| *n != 0);
            let mut line = Line {
                asking,
                id: thread.id.clone(),
                mark: String::new(),
                may,
                answers: who.by_hand,
                stays,
                thread: serde_json::to_value(&thread).unwrap_or_default(),
            };
            line.mark = mark(&line);
            line
        };
        (open.into_iter().map(line).collect(), more)
    }
}

impl Hub {
    fn about_here(&self, who: &Outsider) -> About {
        let projects = self.world().projects.clone();
        let place = |p: shed_ui_core::Project| Place {
            repo: self.repos.of(&p.path),
            id: p.id,
            name: p.name,
        };
        let mut about = About {
            mark: String::new(),
            projects: projects.into_iter().filter(|p| !p.archived).map(place).collect(),
            phones: self.alerted(),
            hand: who.by_hand,
        };
        about.mark = mark(&about);
        about
    }

    fn sheet(&self, who: &Outsider, want: &Want) -> (Sheet, bool) {
        let about = self.about_here(who);
        let (lines, more) = self.world().lines(who);
        let ids: BTreeSet<&String> = lines.iter().map(|l| &l.id).collect();
        let gone: Vec<String> = want.known.keys().filter(|id| !ids.contains(id)).cloned().collect();
        let new = |l: &Line| want.known.get(&l.id) != Some(&l.mark);
        let lines: Vec<Line> = lines.into_iter().filter(new).collect();
        let about = (about.mark != want.about).then_some(about);
        let new = !lines.is_empty() || !gone.is_empty() || about.is_some();
        let sheet = Sheet {
            now: now(),
            lines,
            gone,
            more: u32::try_from(more).unwrap_or(u32::MAX),
            about,
            told: self.tells_of(who.computer.as_deref(), &want.of),
        };
        (sheet, new)
    }
}

async fn stirs(events: &mut Receiver<(u64, Event)>) {
    loop {
        match events.recv().await {
            Ok((
                _,
                Event::Thread { .. }
                | Event::ThreadRemoved { .. }
                | Event::Project { .. }
                | Event::ProjectRemoved { .. }
                | Event::Resync,
            ))
            | Err(RecvError::Lagged(_)) => return,
            Ok(_) => {}
            Err(RecvError::Closed) => std::future::pending().await,
        }
    }
}

/// Tell a linked computer which threads are open here, as soon as something of it is new. It needs no more than to read.
pub async fn list(State(hub): State<Arc<Hub>>, request: Request) -> Response {
    let headers = request.headers().clone();
    let (_, bytes) = match asked(&hub, request, LARGE).await {
        Ok(asked) => asked,
        Err(no) => return no,
    };
    let Ok(want) = serde_json::from_slice::<Want>(&bytes) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, "That is no question").into_response();
    };
    let (want, headers) = (Arc::new(want), Arc::new(headers));
    let mut events = hub.listen();
    let until = Instant::now() + Duration::from_secs(want.wait.min(PATIENCE));
    loop {
        let (own, want, headers) = (Arc::clone(&hub), Arc::clone(&want), Arc::clone(&headers));
        let look = move || own.outsider(&headers).map(|who| own.sheet(&who, &want));
        let looked = tokio::task::spawn_blocking(look).await;
        let (sheet, new) = match looked {
            Ok(Some(looked)) => looked,
            Ok(None) => return StatusCode::UNAUTHORIZED.into_response(),
            Err(_) => return (StatusCode::UNPROCESSABLE_ENTITY, "That did not work").into_response(),
        };
        let left = until.saturating_duration_since(Instant::now());
        if new || left.is_zero() {
            return Json(sheet).into_response();
        }
        if tokio::time::timeout(left, stirs(&mut events)).await.is_ok() {
            tokio::time::sleep(TOGETHER.min(left)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use shed_ui_core::Stand;

    use super::*;

    #[test]
    fn a_row_tells_of_a_message_that_waits_and_names_all_its_repositories() {
        let repo = |name: &str, path: &str| WorkedIn {
            name: name.into(),
            path: path.into(),
        };
        let website = Project {
            name: "Website".into(),
            path: "/code/web".into(),
            ..Project::default()
        };
        let issue = Linked {
            place: Some("issue/7".into()),
            title: "Slow".into(),
            ..Linked::default()
        };
        let thread = Thread {
            unsent: Some(7),
            repos: vec![repo("web", "/code/web"), repo("app", "/code/app")],
            linked: vec![issue],
            ..Thread::default()
        };
        let row = short(thread, &[website]);
        assert_eq!(row.stand(), (Stand::NeedsYou, 7));
        assert_eq!(row.repos, [repo("Website", ""), repo("app", "")]);
        assert_eq!((row.linked[0].title.as_str(), &row.linked[0].place), ("Slow", &None));
    }

    #[test]
    fn a_row_says_that_a_command_runs_but_not_its_words() {
        let line = |what: &str, awaited| {
            let what = what.into();
            let runs = Some(Runs {
                what,
                awaited,
                ..Runs::default()
            });
            let row = short(
                Thread {
                    runs,
                    ..Thread::default()
                },
                &[],
            );
            row.runs.unwrap().line(0)
        };
        assert_eq!(line("/code/web/run --token abc", false), "Still runs: a command");
        assert_eq!(line("/code/web/run --token abc", true), "Waiting for a command");
        assert_eq!(line("", true), "Working");
    }

    #[test]
    fn a_row_says_what_a_helper_asks_or_why_it_failed() {
        for status in [Status::Approval, Status::Failed] {
            let above = Thread {
                id: "a".into(),
                ..Thread::default()
            };
            let below = Thread {
                id: "b".into(),
                parent: Some("a".into()),
                task: true,
                status,
                asks: Some("Which colour?".into()),
                error: Some("The disk is full".into()),
                ..Thread::default()
            };
            let row = short(Raised::new(&[&above, &below]).raise(&above), &[]);
            let says = match status {
                Status::Approval => row.asks,
                _ => row.error,
            };
            let want = if status == Status::Approval {
                "Which colour?"
            } else {
                "The disk is full"
            };
            assert_eq!((row.status, says.as_deref()), (status, Some(want)));
        }
    }
}
