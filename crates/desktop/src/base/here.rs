use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::{AnyView, Context, Entity, EntityId, EventEmitter, FocusHandle, WeakEntity};
use shed_ui_client::{Link, Session};
use shed_ui_core::place::within;
use shed_ui_core::store::Sections;
use shed_ui_core::timeline::{self, Noise, Row};
use shed_ui_core::{Action, Approval, Defaults, Git, Named, Project, Reach, Script, Snapshot, Thread};

use crate::base::asks::Card;
use crate::base::feature::Feature;
use crate::base::part::Fitted;
use crate::base::prefs::Prefs;
use crate::base::stops::inside;
use crate::base::trail::Trail;
use shed_ui_kit::Field;

/// What the main area shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    Draft(Option<String>),
    Thread(String),
    Page(String),
}

/// The open thread, without its timeline.
#[derive(Debug, Clone, Default)]
pub struct Open {
    pub thread: Thread,
    pub approval: Option<Approval>,
    pub modes: Vec<Named>,
    pub mode: Option<String>,
    pub commands: Vec<Named>,
    pub terminals: Vec<String>,
    pub queued: Vec<String>,
    pub keys: Vec<u64>,
}

/// What covers the window until it is dismissed.
#[derive(Clone)]
pub struct Dialog {
    pub width: f32,
    pub view: AnyView,
    pub focus: Option<FocusHandle>,
}

/// What a feature wants from the window.
pub enum Wish {
    Show(View),
    Into(View, News),
    Notice(String, bool),
    Offer(String),
    Open(Dialog),
    Dismiss,
    Panel(&'static str),
    Apart(String),
    Git,
    Repo(Option<String>),
    Again,
    Tell(News),
}

/// What every feature hears. One feature reaches another only this way.
#[derive(Clone)]
pub enum News {
    Leaving,
    Prefs,
    Entered,
    Active,
    Synced(Rc<Synced>),
    Shown(&'static str),
    Opened(&'static str),
    Stale(&'static str),
    Prompt,
    Words(String),
    Begin(String),
    Use(Vec<Thread>),
    Join(String),
    Undo,
    Quote(String),
    Aside(String),
    Slash(&'static str, String),
    Fill(Action, Option<String>),
    Heard,
    Dictate(WeakEntity<Field>),
    Kept(String, String),
    Reading(u64),
    Along,
    Pressed(String, usize),
    ReadFrom(String, usize),
    Finish,
    Forget,
    Card,
    Send,
    Sent,
    Next,
    Attach(Vec<PathBuf>),
    Picture(String, Vec<u8>),
    Changes(u64),
    Ship,
    AddProject,
    Search,
    Palette,
    Follow(String),
    File(String, Option<u32>),
    Look(String),
    Reach(String, u64),
    Run(String),
    Address(String),
    Beside,
    Pull,
}

/// What a round of events from the service changed.
pub struct Synced {
    /// The snapshot before this round, when it changed.
    pub before: Option<Snapshot>,
    pub relinked: bool,
}

/// What the whole window knows. A feature's own state stays in the feature.
pub struct Here {
    pub session: Option<Arc<Session>>,
    pub link: Link,
    /// The one thread this window is for.
    pub alone: Option<String>,
    view: View,
    /// Where leaving the settings goes.
    pub before: View,
    pub snap: Snapshot,
    /// The project the sidebar is limited to.
    pub filter: Option<String>,
    pub open: Option<Open>,
    pub git: Option<Git>,
    pub choice: Defaults,
    pub prefs: Prefs,
    pub tab: Option<&'static str>,
    /// Whether a dialog was over the window as it was drawn last.
    pub covered: bool,
    /// How wide the main area is, as it was drawn last.
    pub main: f32,
    /// How wide the panel beside it is, as it was drawn last.
    pub beside: f32,
    /// The panel that was open last.
    pub last_tab: Option<&'static str>,
    /// What is being dictated, while something is.
    pub heard: Option<String>,
    /// Dictation is on.
    pub dictates: bool,
    /// The prompt's field.
    pub prompt: Option<EntityId>,
    /// The open page's title, and whether another page is above it.
    pub page: Option<(String, Option<String>)>,
    pub features: &'static [Feature],
    pub parts: Rc<[Rc<dyn Fitted>]>,
    /// The cards that wait for the person, by thread and request, with what was filled in.
    pub cards: HashMap<(String, String), Entity<Card>>,
    trail: Trail,
    met: bool,
    menu: Option<String>,
    shut: Option<(String, Instant)>,
}

impl EventEmitter<Wish> for Here {}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A number that was never used before.
pub fn fresh() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Here {
    pub fn new(alone: Option<String>, features: &'static [Feature], prefs: Prefs) -> Self {
        let first = alone.clone().or_else(|| prefs.last.clone());
        Self {
            session: None,
            link: Link::Connecting,
            view: first.map_or(View::Draft(None), View::Thread),
            alone,
            before: View::Draft(None),
            snap: Snapshot::default(),
            filter: None,
            open: None,
            git: None,
            choice: Defaults::default(),
            prefs,
            tab: None,
            covered: false,
            main: 0.,
            beside: 0.,
            last_tab: None,
            heard: None,
            dictates: false,
            prompt: None,
            page: None,
            features,
            parts: Rc::from([]),
            cards: HashMap::new(),
            trail: Trail::default(),
            met: false,
            menu: None,
            shut: None,
        }
    }

    /// Let go of the features and the connection, which would keep each other alive after the window.
    pub fn end(&mut self) {
        self.parts = Rc::from([]);
        self.cards.clear();
        self.session = None;
    }

    /// What the main area shows. Only [`Self::enter`] changes it, and only the window calls that.
    pub const fn view(&self) -> &View {
        &self.view
    }

    /// What to show instead, when the open thread is not there, or when the app opens on a new one and now knows the projects.
    pub fn instead(&mut self) -> Option<View> {
        if self.link != Link::Online {
            return None;
        }
        let first = !std::mem::replace(&mut self.met, true);
        let view = match &self.view {
            View::Thread(id) if self.snap.threads.iter().all(|t| t.id != *id) => self.behind(),
            View::Draft(None) if first => self.new_thread(),
            _ => return None,
        };
        (view != self.view).then_some(view)
    }

    /// What is behind the open thread: the one that was open before it, or a new one.
    pub fn behind(&self) -> View {
        self.last_thread().unwrap_or_else(|| self.new_thread())
    }

    pub(crate) fn new_thread(&self) -> View {
        let own = self.open.as_ref().and_then(|o| o.thread.project.clone());
        View::Draft(own.or_else(|| self.snap.newest().map(|p| p.id.clone())))
    }

    fn there(&self) -> impl Fn(&View) -> bool + use<> {
        let known: Vec<String> = self.snap.threads.iter().map(|t| t.id.clone()).collect();
        move |view| !matches!(view, View::Thread(id) if !known.contains(id))
    }

    pub fn step(&mut self, back: bool) -> Option<View> {
        let there = self.there();
        self.trail.step(back, there).filter(|_| self.alone.is_none())
    }

    pub(crate) fn last_thread(&self) -> Option<View> {
        let last = self.trail.last_thread(self.thread_id(), self.there());
        last.filter(|_| self.alone.is_none())
    }

    /// Every thread in its section, also what the list leaves out right now.
    pub fn every(&self) -> Sections {
        let store = self.session.as_ref().map(|s| s.store());
        store.map_or_default(|store| store.sections(&Reach::Here, "", None))
    }

    /// The threads that were open last, then others that are open, as the lists show them.
    pub fn recent(&self, count: usize) -> Vec<Thread> {
        let raised = self.session.as_ref().map_or_default(|s| s.store().raised(&Reach::Here));
        let known = |id: &&str| raised.iter().find(|t| t.id == **id);
        let last = self.trail.threads();
        let last = last.iter().filter_map(known);
        let every = self.every();
        let open = every.open.iter().chain(&every.working);
        let mut out: Vec<Thread> = Vec::new();
        for thread in last.chain(open) {
            if out.len() < count
                && Some(thread.id.as_str()) != self.thread_id()
                && out.iter().all(|t| t.id != thread.id)
            {
                out.push(thread.clone());
            }
        }
        out
    }

    /// Show something else.
    pub fn enter(&mut self, view: View) {
        let settings = |view: &View| matches!(view, View::Page(place) if inside(place));
        if settings(&view) && !settings(&self.view) {
            self.before = self.view.clone();
        }
        if let (View::Thread(id), Some(session)) = (&self.view, &self.session) {
            session.close(id);
        }
        if matches!(view, View::Draft(_)) {
            let needs_thread = |id| {
                let mut panels = self.features.iter().filter_map(|f| f.panel);
                panels.any(|p| p.id == id && p.needs_thread)
            };
            self.tab = self.tab.filter(|id| !needs_thread(*id));
        }
        self.trail.visit(&self.view);
        self.trail.visit(&view);
        (self.view, self.open, self.git) = (view, None, None);
    }

    pub(crate) fn thread_id(&self) -> Option<&str> {
        match &self.view {
            View::Thread(id) => Some(id),
            View::Draft(_) | View::Page(_) => None,
        }
    }

    pub(crate) fn repo_id(&self) -> Option<String> {
        let at = self.git.as_ref().and_then(|g| g.at.as_deref());
        self.thread_id().map(|id| within(id, at))
    }

    /// The thread, or the project of a new one: where files are looked up.
    pub fn place(&self) -> Option<String> {
        match &self.view {
            View::Thread(id) => Some(id.clone()),
            View::Draft(project) => project.clone(),
            View::Page(_) => None,
        }
    }

    pub(crate) fn next_project(&self) -> Option<String> {
        let last = || self.snap.newest().map(|p| p.id.clone());
        let known = |id: &String| self.snap.threads.iter().find(|t| t.id == *id);
        match &self.view {
            View::Draft(project) => project.clone(),
            View::Thread(id) => known(id).and_then(|t| t.project.clone()),
            View::Page(_) => self
                .filter
                .clone()
                .filter(|id| self.project(id).is_some())
                .or_else(last),
        }
    }

    pub(crate) const fn writes(&self) -> bool {
        matches!(self.view, View::Draft(_) | View::Thread(_))
    }

    pub(crate) const fn has_panel(&self) -> bool {
        self.tab.is_some() && self.writes()
    }

    /// Where the files of what is shown are.
    pub fn folder(&self) -> Option<PathBuf> {
        let cwd = self.open.as_ref().map(|o| o.thread.cwd.clone());
        cwd.or_else(|| Some(self.project(&self.place()?)?.path.clone()))
            .map(PathBuf::from)
    }

    pub(crate) fn page_place(&self) -> Option<&str> {
        match &self.view {
            View::Page(place) => Some(place),
            _ => None,
        }
    }

    pub(crate) fn scripts(&self) -> Vec<Script> {
        let project = self.open.as_ref().and_then(|o| o.thread.project.as_ref());
        let project = project.and_then(|id| self.project(id));
        project.map_or_default(Project::all_scripts)
    }

    pub fn project(&self, id: &str) -> Option<&Project> {
        self.snap.projects.iter().find(|p| p.id == id)
    }

    /// The open thread's rows, with these groups turned over.
    pub fn rows(&self, folds: &std::collections::BTreeSet<u64>, noise: Noise) -> Vec<Row> {
        let (Some(id), Some(session)) = (self.thread_id(), &self.session) else {
            return Vec::new();
        };
        let store = session.store();
        store
            .details
            .get(id)
            .map_or_default(|d| timeline::rows(&d.items, folds, noise))
    }

    /// How wide the list of threads is, when it is shown.
    pub fn side(&self) -> Option<f32> {
        (self.prefs.sidebar_open && self.alone.is_none()).then_some(self.prefs.sidebar)
    }

    pub fn menu(&self, id: &str) -> bool {
        self.menu.as_deref() == Some(id)
    }

    pub(crate) fn no_menu(&mut self) -> bool {
        self.menu.take().is_some()
    }

    pub(crate) fn toggle_menu(&mut self, id: String, cx: &mut Context<Self>) {
        let shut = self
            .shut
            .take()
            .is_some_and(|(m, at)| m == id && at.elapsed() < Duration::from_millis(400));
        self.menu = (!shut && !self.menu(&id)).then_some(id);
        cx.notify();
    }

    pub(crate) fn close_menu(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.menu(id) {
            self.shut = self.menu.take().map(|m| (m, Instant::now()));
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(last: Option<&str>) -> Here {
        let mut prefs = Prefs::default();
        prefs.last = last.map(str::to_owned);
        Here::new(None, &[], prefs)
    }

    fn knows(here: &mut Here, threads: &[&str]) {
        let thread = |id: &&str| Thread {
            id: (*id).to_owned(),
            ..Thread::default()
        };
        here.link = Link::Online;
        here.snap.threads = threads.iter().map(thread).collect();
        here.snap.projects = vec![Project {
            id: "p".into(),
            ..Project::default()
        }];
    }

    #[test]
    fn it_opens_on_the_last_thread_or_on_a_new_one() {
        let new = || View::Draft(Some("p".into()));
        let mut last = here(Some("a"));
        assert_eq!(last.view(), &View::Thread("a".into()));
        assert_eq!(last.instead(), None);
        knows(&mut last, &["a"]);
        assert_eq!(last.instead(), None);
        let mut gone = here(Some("a"));
        knows(&mut gone, &["b"]);
        assert_eq!(gone.instead(), Some(new()));
        let mut none = here(None);
        assert_eq!(none.instead(), None);
        knows(&mut none, &["b"]);
        assert_eq!((none.instead(), none.instead()), (Some(new()), None));
    }

    #[test]
    fn behind_a_thread_that_goes_is_the_one_before_it() {
        let mut here = here(Some("a"));
        knows(&mut here, &["a", "b"]);
        here.enter(View::Thread("b".into()));
        knows(&mut here, &["a"]);
        assert_eq!(here.instead(), Some(View::Thread("a".into())));
        here.enter(View::Thread("a".into()));
        knows(&mut here, &[]);
        assert_eq!(here.instead(), Some(View::Draft(Some("p".into()))));
    }
}
