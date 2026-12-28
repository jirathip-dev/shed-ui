use crate::page::{Glyph, Part, Stop};

pub(super) const STOP: (u16, Stop) = (
    110,
    Stop::new("Work", "Tools and secrets", Glyph::Key, "tools")
        .about("What your agents can use, and the keys for it")
        .parts(&[
            Part::new("MCP servers", "tools", "built in tools web search"),
            Part::new("Skills", "skills", "hide show"),
            Part::new("Secrets", "secrets", "key token keychain 1password password"),
        ]),
);
