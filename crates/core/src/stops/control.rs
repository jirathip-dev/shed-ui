use crate::control::NAME;
use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    437,
    Stop::new("Set up", NAME, Glyph::Chat, "control")
        .about("One thread that keeps an eye on the others for you")
        .words("control watch news orders note overview")
        .more(),
);
