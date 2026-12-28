use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    420,
    Stop::new("Set up", "Browser", Glyph::Machine, "chrome")
        .about("What agents see the web with while no app is open")
        .words("agents' browser chrome window")
        .more(),
);
