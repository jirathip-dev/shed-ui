use serde::{Deserialize, Serialize};

use crate::Named;

/// Where a thread starts when the service chooses.
pub const ANY: &str = "any";
/// The person's own choice of this computer.
pub const HERE: &str = "here";

/// The other computers new threads can start on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fleet {
    pub computers: Vec<Named>,
    /// New threads go where there is room, unless the person chooses.
    pub spread: bool,
}

/// The other computer a thread moved to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub name: String,
    /// The page that shows it there.
    pub place: String,
}

impl Moved {
    /// Whether the other computer did not say yet that the thread arrived.
    #[must_use]
    pub fn under_way(&self) -> bool {
        self.place.starts_with("computer/")
    }
}

impl Fleet {
    /// What a new thread is told, from what the person chose; none: this computer.
    #[must_use]
    pub fn goal(&self, chosen: Option<&str>) -> Option<String> {
        let known = |id: &str| self.computers.iter().any(|c| c.id == id);
        match chosen {
            Some(HERE) => None,
            Some(id) if known(id) => Some(id.to_owned()),
            _ => (self.spread && !self.computers.is_empty()).then(|| ANY.to_owned()),
        }
    }

    /// What to call that place.
    #[must_use]
    pub fn called(&self, goal: Option<&str>) -> String {
        let known = goal.and_then(|id| self.computers.iter().find(|c| c.id == id));
        match (known, goal) {
            (Some(computer), _) => computer.name.clone(),
            (None, Some(_)) => "Where there is room".to_owned(),
            (None, None) => "This computer".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_wins_and_a_computer_that_is_gone_is_no_choice() {
        let mut fleet = Fleet {
            computers: vec![Named {
                id: "a".into(),
                name: "Server".into(),
            }],
            spread: true,
        };
        assert_eq!(fleet.goal(None).as_deref(), Some(ANY));
        assert_eq!(fleet.goal(Some(HERE)), None);
        assert_eq!(fleet.goal(Some("a")).as_deref(), Some("a"));
        assert_eq!(fleet.goal(Some("b")).as_deref(), Some(ANY));
        fleet.spread = false;
        assert_eq!(fleet.goal(Some("b")), None);
        let names = [Some("a"), Some(ANY), None].map(|goal| fleet.called(goal));
        assert_eq!(names, ["Server", "Where there is room", "This computer"]);
    }
}
