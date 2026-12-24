use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::{AnyView, Context, EventEmitter, FocusHandle};
use shed_ui_client::{Link, Session};
use shed_ui_core::store::Sections;
use shed_ui_core::timeline::{self, Row};
use shed_ui_core::{Action, Approval, Defaults, Git, Named, Project, Snapshot, Thread};

use crate::base::feature::Feature;
use crate::base::part::Fitted;
use crate::base::prefs::Prefs;
use crate::base::stops::inside;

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
    Notice(String, bool),
    Open(Dialog),
    Dismiss,
    Panel(&'static str),
    Git,
    Again,
    Tell(News),
}

/// What every feature hears. One feature reaches another only this way.
#[derive(Clone)]
pub enum News {
    Leaving,
    Entered,
    Active,
    Synced(Rc<Synced>),
    Shown(&'static str),
    Opened(&'static str),
    Stale(&'static str),
    Prompt,
    Words(String),
    Quote(String),
    Aside(String),
    Slash(&'static str, String),
    Fill(Action, Option<String>),
    Unsaid(Option<String>),
    Heard,
    Finish,
    Forget,
    Send,
    Sent,
    Attach(Vec<PathBuf>),
    Picture(String, Vec<u8>),
    Changes(u64),
    Ship,
    AddProject,
    Search,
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
    pub view: View,
    /// Where leaving the settings goes.
    pub before: View,
    pub snap: Snapshot,
    pub sections: Sections,
    /// The project the sidebar is limited to.
    pub filter: Option<String>,
    pub open: Option<Open>,
    pub git: Option<Git>,
    pub choice: Defaults,
    pub prefs: Prefs,
    pub tab: Option<&'static str>,
    /// What is being dictated, while something is.
    pub heard: Option<String>,
    /// The open page's title, and whether another page is above it.
    pub page: Option<(String, Option<String>)>,
    pub features: &'static [Feature],
    pub parts: Rc<[Rc<dyn Fitted>]>,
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
    pub fn new(features: &'static [Feature]) -> Self {
        Self {
            session: None,
            link: Link::Connecting,
            view: View::Draft(None),
            before: View::Draft(None),
            snap: Snapshot::default(),
            sections: Sections::default(),
            filter: None,
            open: None,
            git: None,
            choice: Defaults::default(),
            prefs: Prefs::load(),
            tab: None,
            heard: None,
            page: None,
            features,
            parts: Rc::from([]),
            menu: None,
            shut: None,
        }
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
        (self.view, self.open, self.git) = (view, None, None);
    }

    pub(crate) fn thread_id(&self) -> Option<&str> {
        match &self.view {
            View::Thread(id) => Some(id),
            View::Draft(_) | View::Page(_) => None,
        }
    }

    /// The thread, or the project of a new one: where files are looked up.
    pub fn place(&self) -> Option<String> {
        match &self.view {
            View::Thread(id) => Some(id.clone()),
            View::Draft(project) => project.clone(),
            View::Page(_) => None,
        }
    }

    pub(crate) fn page_place(&self) -> Option<&str> {
        match &self.view {
            View::Page(place) => Some(place),
            _ => None,
        }
    }

    pub fn project(&self, id: &str) -> Option<&Project> {
        self.snap.projects.iter().find(|p| p.id == id)
    }

    /// The open thread's rows, with these groups turned over.
    pub fn rows(&self, folds: &std::collections::BTreeSet<u64>) -> Vec<Row> {
        let (Some(id), Some(session)) = (self.thread_id(), &self.session) else {
            return Vec::new();
        };
        let store = session.store();
        store
            .details
            .get(id)
            .map_or_default(|d| timeline::rows(&d.items, folds))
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
