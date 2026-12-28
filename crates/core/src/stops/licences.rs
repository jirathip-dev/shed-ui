use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    515,
    Stop::new("This app", "Licences", Glyph::Gear, "licences")
        .about("What this app is built with")
        .words("license libraries open source")
        .more(),
);
