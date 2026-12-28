mod agents;
mod chrome;
mod control;
mod diagnostics;
mod guides;
mod issues;
mod licences;
mod machines;
mod more;
mod outside;
mod phones;
mod projects;
mod pulls;
mod schedules;
mod speech;
mod storage;
mod threads;
mod tools;
mod usage;
mod writer;

use crate::page::Stop;

pub(crate) const STOPS: &[(u16, Stop)] = &[
    agents::STOP,
    chrome::STOP,
    control::STOP,
    diagnostics::STOP,
    guides::STOP,
    issues::STOP,
    licences::STOP,
    machines::STOP,
    more::STOP,
    outside::STOP,
    phones::STOP,
    projects::STOP,
    pulls::STOP,
    schedules::STOP,
    speech::STOP,
    storage::STOP,
    threads::STOP,
    tools::STOP,
    usage::STOP,
    writer::STOP,
];
