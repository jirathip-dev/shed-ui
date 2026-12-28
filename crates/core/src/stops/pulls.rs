use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    5,
    Stop::new("Pages", "Pull requests", Glyph::Pull, "pulls")
        .about("What waits to be read or merged")
        .words("merge review changes")
        .more(),
);
