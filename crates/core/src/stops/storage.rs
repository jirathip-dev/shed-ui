use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    505,
    Stop::new("This app", "Storage", Glyph::Folder, "storage")
        .about("What takes room on this computer")
        .words("disk attachments compact messages database")
        .more(),
);
