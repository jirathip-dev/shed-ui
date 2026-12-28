use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    20,
    Stop::new("Pages", "Usage", Glyph::Chart, "usage")
        .about("What your agents used, and what is left")
        .words("tokens cost price limit model")
        .more(),
);
