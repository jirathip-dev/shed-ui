use crate::page::{Glyph, Part, Stop};

pub(super) const STOP: (u16, Stop) = (
    115,
    Stop::new("Work", "Projects", Glyph::Folder, "projects")
        .about("The folders your agents work in, their copies and where the code goes")
        .words("repository")
        .parts(&[
            Part::new(
                "Projects",
                "projects",
                "folder clone archive environment script preparation repository",
            ),
            Part::new("Worktrees", "worktrees", "copy checkout branch folder"),
            Part::new(
                "Sites",
                "source",
                "source control git github gitlab account token pull merge push",
            ),
        ]),
);
