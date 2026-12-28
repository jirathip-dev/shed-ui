/// What Return may do with a command that Search found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Letting {
    Return,
    Chosen,
    Never,
}

const RETURN: [&str; 30] = [
    "around::Back",
    "around::Forward",
    "around::LastThread",
    "chat::FindInThread",
    "chat::PromptAfter",
    "chat::PromptBefore",
    "composer::Attach",
    "composer::PickAccess",
    "composer::PickBranch",
    "composer::PickEffort",
    "composer::PickModel",
    "far::MoveThread",
    "glass::ShowDevices",
    "home::OpenHome",
    "linked::LinkItem",
    "projects::AddProject",
    "projects::PickFolder",
    "review::SeekBeside",
    "settings::OpenSettings",
    "sidebar::NewAlone",
    "sidebar::NewThread",
    "sidebar::Next",
    "sidebar::PickPlace",
    "sidebar::Previous",
    "sidebar::Search",
    "sidebar::ShowDetails",
    "sidebar::ShowList",
    "welcome::OpenWelcome",
    "pages::OpenPulls",
    "pages::OpenUsage",
];

const NEVER: [&str; 9] = [
    "aside::ToggleAside",
    "browser::ToggleBrowser",
    "composer::SendOther",
    "composer::SendQueued",
    "files::ToggleFiles",
    "glass::ToggleGlass",
    "palette::OpenPalette",
    "review::ToggleDiff",
    "terminal::ToggleTerminal",
];

pub(crate) fn letting(action: &str) -> Letting {
    if RETURN.contains(&action) {
        Letting::Return
    } else if NEVER.contains(&action) {
        Letting::Never
    } else {
        Letting::Chosen
    }
}

/// Every command that is named here.
#[cfg(test)]
pub fn named() -> impl Iterator<Item = &'static str> {
    RETURN.into_iter().chain(NEVER)
}

#[cfg(test)]
mod tests {
    use super::{Letting, letting};

    #[test]
    fn return_never_runs_what_nobody_let_in() {
        assert_eq!(letting("sidebar::NewThread"), Letting::Return);
        for name in [
            "composer::StopTurn",
            "ship::ShipIt",
            "fork::RestartAgent",
            "some::NewOne",
        ] {
            assert_eq!(letting(name), Letting::Chosen, "{name}");
        }
        for name in ["composer::SendQueued", "composer::SendOther"] {
            assert_eq!(letting(name), Letting::Never, "{name}");
        }
    }
}
