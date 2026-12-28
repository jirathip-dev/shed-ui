use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    510,
    Stop::new("This app", "Health", Glyph::Check, "diagnostics")
        .about("Whether everything works, and what went wrong")
        .words("diagnostics log memory processor version running programs doctor")
        .more(),
);
