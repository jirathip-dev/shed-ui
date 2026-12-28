use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    305,
    Stop::new("Seldom needed", "More", Glyph::Gear, "more")
        .about("Voice, simulators, the browser, storage and the rest"),
);
