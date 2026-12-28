mod accounts;
mod agents;
mod chrome;
mod diagnostics;
mod issues;
mod licences;
mod machines;
mod outside;
mod phones;
mod projects;
mod pulls;
mod push;
mod schedules;
mod secrets;
mod skills;
mod source;
mod storage;
mod threads;
mod tools;
mod usage;
mod worktrees;

use crate::page::Stop;

pub(crate) const STOPS: &[(u16, Stop)] = &[
    accounts::STOP,
    agents::STOP,
    chrome::STOP,
    diagnostics::STOP,
    issues::STOP,
    licences::STOP,
    machines::STOP,
    outside::STOP,
    phones::STOP,
    projects::STOP,
    pulls::STOP,
    push::STOP,
    schedules::STOP,
    secrets::STOP,
    skills::STOP,
    source::STOP,
    storage::STOP,
    threads::STOP,
    tools::STOP,
    usage::STOP,
    worktrees::STOP,
];
