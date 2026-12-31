use shed_ui_core::control;
use shed_ui_core::repos::TINTS;
use shed_ui_core::store::{Board, Lists};
use shed_ui_core::{
    Action, Agent, Defaults, Git, Hand, Kept, Linked, ListKind, ListOrder, Named, NextStep, Project, Pull, Pulls,
    Reach, RepoTag, Script, Stand, Status, Thread, fmt as text, place,
};

use crate::Connection;

#[uniffi::export]
impl Connection {
    /// All that the first screen shows of these computers, read at one moment. A search looks in every project.
    #[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
    pub fn board(&self, reach: Reach, query: &str, project: Option<String>, order: ListOrder) -> Board {
        self.session.store().board(&reach, query, project.as_deref(), order)
    }

    /// The lists of [`Self::board`] alone, for another search, project or order.
    #[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
    pub fn lists(&self, reach: Reach, query: &str, project: Option<String>, order: ListOrder) -> Lists {
        self.session.store().lists(&reach, query, project.as_deref(), order)
    }

    /// The projects of these computers. One that is on several is there once.
    #[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
    pub fn projects(&self, reach: Reach) -> Vec<Project> {
        self.session.store().snapshot.projects_of(&reach)
    }

    /// The projects to choose from on these computers.
    #[must_use]
    pub fn project_choices(&self, reach: &Reach) -> Vec<Named> {
        self.session.store().snapshot.project_choices(reach)
    }

    /// The computers that have a project and may start a thread in it, this one first.
    pub fn places(&self, project: &str) -> Vec<Named> {
        self.session.store().snapshot.places(project)
    }

    /// What the menu of a thread offers about the control thread, from the top down. Empty for one that cannot be it.
    pub fn control_menu(&self, thread: &str) -> Vec<Action> {
        self.session.store().control_menu(thread)
    }

    /// What to say where the control thread would be, while there is none.
    pub fn control_hint(&self) -> Option<String> {
        self.session.store().control_hint()
    }

    /// Say that the person has this text in the composer of a thread, on every change of it. It is cheap to call.
    pub fn writes(&self, thread: &str, text: &str) {
        self.session.writes(thread, text);
    }
}

/// The orders to choose from, from the top down.
#[uniffi::export]
#[must_use]
pub fn list_orders() -> Vec<ListOrder> {
    ListOrder::ALL.to_vec()
}

/// What the menu calls an order.
#[uniffi::export]
#[must_use]
pub fn list_order_name(order: ListOrder) -> String {
    order.name().to_owned()
}

/// What the control thread is called, also as the label of its mark.
#[uniffi::export]
#[must_use]
pub fn control_name() -> String {
    control::NAME.to_owned()
}

/// Whether the menu of a thread offers to settle and to snooze it.
#[uniffi::export]
#[must_use]
pub fn thread_can_be_put_away(thread: &Thread) -> bool {
    thread.can_be_put_away()
}

/// What settles a thread of a linked computer from its row, when that is possible now.
#[uniffi::export]
#[must_use]
pub fn thread_settles_there(thread: &Thread) -> Option<Action> {
    thread.settles_there()
}

/// What stands above parts of this kind.
#[uniffi::export]
#[must_use]
pub fn list_heading(kind: ListKind) -> String {
    kind.heading().to_owned()
}

/// Where a thread works, the latest first; its project while it changed nothing.
#[uniffi::export]
#[must_use]
pub fn thread_repositories(thread: &Thread, projects: &[Project]) -> Vec<RepoTag> {
    thread.repositories(projects)
}

/// How many colours repositories have. A tint counts steps of this many around the colour wheel.
#[uniffi::export]
#[must_use]
pub fn repository_tints() -> u32 {
    TINTS
}

/// Whether there is something left to commit, push or open a pull request for.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn unfinished(git: Git, pull_request: bool) -> bool {
    git.unfinished(pull_request)
}

/// How a branch stands, such as `Clean` or `3 changed files +10 -2`.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn git_state(git: Git) -> String {
    git.state()
}

/// What to do next with a branch, given whether there is a pull request.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn git_next(git: Git, pull_request: bool) -> NextStep {
    git.next(pull_request)
}

/// The id of one repository of a thread or project.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn repo_id(id: &str, name: Option<String>) -> String {
    place::within(id, name.as_deref())
}

/// The page of a thread's pull request.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn pull_place(thread: Thread, git: Option<Git>) -> Option<String> {
    place::pull_place(&thread, git.as_ref())
}

/// What is worth telling about a thread whose stage was `was` before.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn news(thread: Thread, was: Status) -> Option<String> {
    thread.news(was).map(str::to_owned)
}

/// What is worth telling when an agent on another computer begins to ask, by how the thread stood before.
#[uniffi::export]
#[must_use]
pub fn far_news(thread: &Thread, was: &Thread) -> Option<String> {
    thread.far_news(was)
}

/// What is worth telling once when a thread waits for a command for long, by how it stood before.
#[uniffi::export]
#[must_use]
pub fn slow_news(thread: &Thread, was: &Thread) -> Option<String> {
    thread.slow_news(was)
}

/// A link to a thread, for a prompt.
#[uniffi::export]
#[must_use]
pub fn thread_link(thread: &Thread) -> String {
    thread.link()
}

/// Every script a project offers.
#[uniffi::export]
#[must_use]
pub fn project_scripts(project: &Project) -> Vec<Script> {
    project.all_scripts()
}

/// What a project's new threads start with.
#[uniffi::export]
#[must_use]
pub fn project_starts(project: &Project, usual: &Defaults) -> Defaults {
    project.starts(usual)
}

/// What a linked thing is called.
#[uniffi::export]
#[must_use]
pub fn linked_name(item: &Linked) -> String {
    item.called()
}

#[uniffi::export]
#[must_use]
pub fn worker(thread: &Thread, agents: &[Agent]) -> String {
    text::worker(thread, agents)
}

#[uniffi::export]
#[must_use]
pub fn folder_name(path: &str) -> String {
    text::folder_name(path).to_owned()
}

/// How a thread stands, as a row says it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Standing {
    pub stand: Stand,
    pub word: String,
    pub since: u64,
}

/// How a thread stands and since when.
#[uniffi::export]
#[must_use]
pub fn thread_stand(thread: &Thread) -> Standing {
    let (stand, since) = thread.stand();
    Standing {
        stand,
        word: stand.word().to_owned(),
        since,
    }
}

/// Where a thread stands for everybody who waits for it: it works while a command of it has to end, although no turn runs.
#[uniffi::export]
#[must_use]
pub fn thread_stage(thread: &Thread) -> Status {
    thread.stage()
}

/// What a thread says of the commands that still run after its turn.
#[uniffi::export]
#[must_use]
pub fn thread_runs(thread: &Thread, now: u64) -> Option<String> {
    thread.runs.as_ref().map(|runs| runs.line(now))
}

/// A change of a thread that waits for the end of its turn: the kind to take it back by, and what the thread says of it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Later {
    pub kind: String,
    pub line: String,
}

/// The changes of a thread that wait for the end of its turn.
#[uniffi::export]
#[must_use]
pub fn thread_later(thread: &Thread) -> Vec<Later> {
    let later = |kept: &Kept| Later {
        kind: kept.change.kind().to_owned(),
        line: kept.line(),
    };
    thread.kept.iter().map(later).collect()
}

/// The agents a thread had, in order, the current one last.
#[uniffi::export]
#[must_use]
pub fn thread_crew(thread: &Thread) -> Vec<Hand> {
    thread.crew()
}

/// The agents to draw at a row: those the thread had, those that work for it now, and the current one last.
#[uniffi::export]
#[must_use]
pub fn thread_marks(thread: &Thread) -> Vec<Hand> {
    thread.marks()
}

/// How many agents work for a thread now, in words.
#[uniffi::export]
#[must_use]
pub fn thread_helped(thread: &Thread) -> Option<String> {
    thread.helped()
}

/// The agents a thread had in words, such as `Claude, then Codex`.
#[uniffi::export]
#[must_use]
pub fn thread_hands(thread: &Thread) -> String {
    thread.hands()
}

/// What a thread does, for how long, and what it did before.
#[uniffi::export]
#[must_use]
pub fn thread_goes(thread: &Thread, now: u64) -> String {
    thread.goes(now)
}

/// Why a thread needs the person, as one line of plain text. Only for a thread of a list or of [`Connection::raised`].
#[uniffi::export]
#[must_use]
pub fn thread_reason(thread: &Thread, now: u64) -> Option<String> {
    thread.reason(now)
}

/// The pull requests of a thread, its own first, each once.
#[uniffi::export]
#[must_use]
pub fn thread_pulls(thread: &Thread) -> Vec<Pull> {
    thread.pulls()
}

/// What a row shows of them.
#[uniffi::export]
#[must_use]
pub fn thread_pulled(thread: &Thread) -> Option<Pulls> {
    thread.pulled()
}
