use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    435,
    Stop::new("Set up", "Threads", Glyph::Archive, "threads")
        .about("When they settle and go away, and when they go on")
        .words("rules settle archive snooze clean up awake sleep usage limit resume")
        .more(),
);
