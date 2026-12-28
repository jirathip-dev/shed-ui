use shed_ui_core::folders::{self, Folder};
use shed_ui_core::home::{Headline, Tally};
use shed_ui_core::shelf::{self, Run};
use shed_ui_core::store::Sections;
use shed_ui_core::{
    Agent, Defaults, Git, Hand, Home, Linked, Project, Pull, Pulls, Script, Stand, Status, Thread, fmt as text, place,
};

/// A list in order, cut where the group changes.
#[uniffi::export]
#[must_use]
pub fn thread_runs(threads: Vec<Thread>) -> Vec<Run> {
    shelf::runs(threads)
}

/// The open and working threads by project.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn project_folders(sections: Sections, projects: Vec<Project>) -> Vec<Folder> {
    folders::folders(&sections, &projects)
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

/// The same in words, such as `Claude, then Codex`.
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
