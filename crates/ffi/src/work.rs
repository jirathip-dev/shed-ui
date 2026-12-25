use shed_ui_core::folders::{self, Folder};
use shed_ui_core::shelf::{self, Run};
use shed_ui_core::store::Sections;
use shed_ui_core::{Agent, Defaults, Git, Linked, Project, Script, Status, Thread, fmt as text, place};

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

/// Whether a guest wrote since so many messages waited.
#[uniffi::export]
#[must_use]
#[expect(clippy::needless_pass_by_value, reason = "Swift hands over what it passes")]
pub fn guest_wrote(thread: Thread, before: Option<u32>) -> bool {
    thread.guest_wrote(before)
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
