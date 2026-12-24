#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "a failed step fails the test"
)]

mod branch;
mod devices;
mod git;
mod mention;
mod own;
mod pages;
mod process;
mod projects;
mod queue;
mod rig;
mod sites;
mod terminals;
mod threads;
mod tools;
mod uploads;
