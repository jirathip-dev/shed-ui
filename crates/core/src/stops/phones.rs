use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    410,
    Stop::new("Set up", "Simulators and phones", Glyph::Phone, "phones")
        .about("Have an iPhone, iPad or Android beside a thread")
        .words("emulator device xcode adb")
        .more(),
);
