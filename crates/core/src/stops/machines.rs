use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    205,
    Stop::new("Computers", "Machines", Glyph::Machine, "machines")
        .about("Your computers, how busy they are, and how to add one")
        .words("ssh link cloud processor memory disk spread room"),
);
