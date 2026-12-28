use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    425,
    Stop::new("Set up", "Review guides", Glyph::Check, "guides")
        .about("Which agent puts a pull request in order for you")
        .words("review read wishes")
        .more(),
);
