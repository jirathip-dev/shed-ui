use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    10,
    Stop::new("Pages", "Issues", Glyph::Issue, "issues")
        .about("What is wanted in your projects")
        .words("bug label")
        .more(),
);
