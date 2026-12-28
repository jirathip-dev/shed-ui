use std::collections::BTreeMap;

use gpui::{Global, Pixels, Point};

/// Where the rows of the list stand in the window, by the name of the thread or the group, for a tour that takes pictures.
#[derive(Default)]
pub struct Spots {
    pub places: BTreeMap<String, Point<Pixels>>,
    /// The row that the tour needs in sight.
    pub wanted: Option<String>,
}

impl Global for Spots {}
