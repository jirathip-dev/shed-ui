use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    405,
    Stop::new("Set up", "Voice", Glyph::Chat, "speech")
        .about("Speak a prompt: names to spell right, and who writes it down")
        .words("speech dictation words transcription microphone")
        .more(),
);
