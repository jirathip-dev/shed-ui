pub mod accounts;
pub mod agents;
pub mod chrome;
pub mod computers;
pub mod edits;
pub mod extents;
pub mod flows;
pub mod github;
pub mod going;
pub mod guests;
pub mod guides;
pub mod health;
pub mod hooks;
pub mod issues;
pub mod linked;
pub mod machines;
pub mod models;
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
pub mod trackers;
pub mod usage;
pub mod vault;
pub mod views;
pub mod welcome;
pub mod widgets;
pub mod work;
pub mod workflows;
pub mod writing;

pub use parts::*;

pub(crate) const ENTRIES: &[Doors] = &[
    accounts::ENTRY,
    agents::ENTRY,
    chrome::ENTRY,
    computers::ENTRY,
    flows::ENTRY,
    github::ENTRY,
    going::ENTRY,
    guests::ENTRY,
    guides::ENTRY,
    health::ENTRY,
    hooks::ENTRY,
    issues::ENTRY,
    linked::ENTRY,
    machines::ENTRY,
    models::ENTRY,
    moves::ENTRY,
    outside::ENTRY,
    patches::ENTRY,
    pens::ENTRY,
    phones::ENTRY,
    projects::ENTRY,
    pulls::ENTRY,
    push::ENTRY,
    schedules::ENTRY,
    scratch::ENTRY,
    several::ENTRY,
    sites::ENTRY,
    skills::ENTRY,
    speech::ENTRY,
    stacks::ENTRY,
    system::ENTRY,
    tools::ENTRY,
    trackers::ENTRY,
    usage::ENTRY,
    vault::ENTRY,
    views::ENTRY,
    welcome::ENTRY,
    widgets::ENTRY,
    work::ENTRY,
    workflows::ENTRY,
    writing::ENTRY,
];
