pub mod accounts;
pub mod afar;
pub mod agents;
pub mod chrome;
pub mod cloud;
pub mod computers;
pub mod control;
pub mod edits;
pub mod extents;
pub mod github;
pub mod going;
pub mod guides;
pub mod health;
pub mod helpers;
pub mod hooks;
pub mod issues;
pub mod linked;
pub mod machines;
pub mod models;
pub mod more;
pub mod moves;
pub mod old;
pub mod outside;
pub mod parts;
pub mod patches;
pub mod pens;
pub mod phones;
pub mod projects;
pub mod publish;
pub mod pulls;
pub mod push;
pub mod report;
pub mod schedules;
pub mod scratch;
pub mod scripts;
pub mod several;
pub mod sites;
pub mod skills;
pub mod speech;
pub mod stacks;
pub mod system;
pub mod tools;
pub mod usage;
pub mod vault;
pub mod views;
pub mod welcome;
pub mod work;
pub mod writing;

pub use parts::*;

pub(crate) const ENTRIES: &[Doors] = &[
    accounts::ENTRY,
    afar::ENTRY,
    agents::ENTRY,
    chrome::ENTRY,
    cloud::ENTRY,
    computers::ENTRY,
    control::ENTRY,
    github::ENTRY,
    going::ENTRY,
    guides::ENTRY,
    health::ENTRY,
    helpers::ENTRY,
    hooks::ENTRY,
    issues::ENTRY,
    linked::ENTRY,
    machines::ENTRY,
    models::ENTRY,
    more::ENTRY,
    moves::ENTRY,
    outside::ENTRY,
    patches::ENTRY,
    pens::ENTRY,
    phones::ENTRY,
    projects::ENTRY,
    pulls::ENTRY,
    push::ENTRY,
    report::ENTRY,
    schedules::ENTRY,
    scratch::ENTRY,
    several::ENTRY,
    sites::ENTRY,
    skills::ENTRY,
    speech::ENTRY,
    stacks::ENTRY,
    system::ENTRY,
    tools::ENTRY,
    usage::ENTRY,
    vault::ENTRY,
    views::ENTRY,
    welcome::ENTRY,
    work::ENTRY,
    writing::ENTRY,
];
