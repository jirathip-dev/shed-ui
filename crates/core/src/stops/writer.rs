use crate::page::{Glyph, Stop};

pub(super) const STOP: (u16, Stop) = (
    430,
    Stop::new("Set up", "Writing", Glyph::Branch, "writer")
        .about("Who writes titles and commit messages")
        .words("name branch suggest next message model api key commit pull request")
        .more(),
);
