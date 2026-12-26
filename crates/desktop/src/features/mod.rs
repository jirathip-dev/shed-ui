mod alerts;
mod apart;
mod around;
mod aside;
mod boards;
mod browser;
mod chat;
mod composer;
mod devices;
mod far;
mod files;
mod fork;
mod glass;
mod guests;
mod limits;
mod linked;
mod pages;
mod palette;
mod projects;
mod publish;
mod review;
mod settings;
mod ship;
mod sidebar;
mod sketches;
mod snaps;
mod strains;
mod terminal;
mod voice;
mod welcome;

use crate::base::feature::Feature;

pub(crate) static FEATURES: &[Feature] = &[
    alerts::FEATURE,
    apart::FEATURE,
    around::FEATURE,
    aside::FEATURE,
    boards::FEATURE,
    browser::FEATURE,
    chat::FEATURE,
    composer::FEATURE,
    devices::FEATURE,
    far::FEATURE,
    files::FEATURE,
    fork::FEATURE,
    glass::FEATURE,
    guests::FEATURE,
    limits::FEATURE,
    linked::FEATURE,
    pages::FEATURE,
    palette::FEATURE,
    projects::FEATURE,
    publish::FEATURE,
    review::FEATURE,
    settings::FEATURE,
    ship::FEATURE,
    sidebar::FEATURE,
    sketches::FEATURE,
    snaps::FEATURE,
    strains::FEATURE,
    terminal::FEATURE,
    voice::FEATURE,
    welcome::FEATURE,
];
