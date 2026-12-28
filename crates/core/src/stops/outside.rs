use crate::page::{Glyph, Part, Stop};

pub(super) const STOP: (u16, Stop) = (
    210,
    Stop::new("Computers", "Devices and other apps", Glyph::Phone, "outside")
        .about("What may use this computer from elsewhere, and what your phone is told")
        .parts(&[
            Part::new("Other apps", "outside", "mcp code web hook terminal command allow host"),
            Part::new("Phone notifications", "push", "notice alert apple key device"),
        ]),
);
