use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    15,
    Stop::new("Pages", "Scheduled tasks", Glyph::Clock, "schedules")
        .about("What starts by itself, and when")
        .words("cron once daily web hook")
        .more(),
);
