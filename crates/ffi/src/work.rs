use shed_ui_core::control;
use shed_ui_core::home::{Happening, Headline, Tally};
use shed_ui_core::repos::TINTS;
use shed_ui_core::{
    Action, Agent, Defaults, Git, Hand, Home, Linked, ListKind, ListOrder, ListPart, Project, Pull, Pulls, RepoTag,
    Script, Stand, Status, Thread, fmt as text, place,
};

use crate::Connection;

#[uniffi::export]
impl Connection {
    /// The parts of the list of threads, from the top down. No thread is in two of them.
    #[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
    pub fn parts(&self, query: &str, project: Option<String>, order: ListOrder) -> Vec<ListPart> {
        self.session.store().parts(query, project.as_deref(), order)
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

    /// Every thread as the lists show it. A widget, a Live Activity or a card takes how a thread stands from here.
    pub fn raised(&self) -> Vec<Thread> {
        self.session.store().raised()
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

/// What is worth telling about a thread that stood at `was` before.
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

/// What to call the way to the `place` of an entry of Home that has a thread too.
#[uniffi::export]
#[must_use]
pub fn leads_to(entry: &Happening) -> String {
    entry.leads_to().to_owned()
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

/// Who wrote the headline of Home and how long ago.
#[uniffi::export]
#[must_use]
pub fn headline_wrote(headline: &Headline, now: u64) -> Option<String> {
    headline.wrote(now)
}

/// The number to put beside the word Home.
#[uniffi::export]
#[must_use]
pub fn tally_led(count: Tally) -> u32 {
    count.led()
}

/// What stands below the entries that wait for the person, those that run and those that are done, when more are left out.
#[uniffi::export]
#[must_use]
pub fn tally_left_out(more: Tally) -> Vec<Option<String>> {
    more.left_out().into()
}

/// The one sentence of Home while there is nothing else to show.
#[uniffi::export]
#[must_use]
pub fn home_calm(home: &Home) -> Option<String> {
    home.calm().map(str::to_owned)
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
