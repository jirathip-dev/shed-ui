use serde::{Deserialize, Serialize};

use crate::model::unset;

/// A permission request that holds a turn.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub id: String,
    #[serde(default, skip_serializing_if = "unset")]
    pub asking: u64,
    pub tool: String,
    pub detail: String,
    pub options: Vec<Choice>,
    /// The questions of an agent in parts. None for a permission, for a form with other fields, and from an older service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<crate::Questions>,
}

impl Approval {
    /// Agents often repeat the command as the title.
    #[must_use]
    pub fn heading(&self) -> &str {
        if self.tool.trim() == self.detail.trim() || self.tool.is_empty() {
            "The agent asks for your approval"
        } else {
            &self.tool
        }
    }

    /// The answers with the safest first and "allow once" last, and whether they are too long to sit side by side.
    #[must_use]
    pub fn answers(&self) -> (Vec<Choice>, bool) {
        let mut options = self.options.clone();
        options.sort_by_key(|o| match o.kind.as_str() {
            "allow_once" => 2,
            "allow_always" => 1,
            _ => 0,
        });
        let long = options.iter().any(|o| o.name.chars().count() > 32);
        (options, long)
    }
}

/// One answer to an [`Approval`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
    /// `allow_once`, `allow_always`, `reject_once` or `reject_always`.
    pub kind: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_go_from_no_to_once_and_stack_when_long() {
        let choice = |name: &str, kind: &str| Choice {
            id: kind.into(),
            name: name.into(),
            kind: kind.into(),
        };
        let mut approval = Approval {
            tool: "ls".into(),
            detail: "ls".into(),
            options: vec![
                choice("Yes", "allow_once"),
                choice("Always", "allow_always"),
                choice("No", "reject_once"),
            ],
            ..Approval::default()
        };
        let (options, long) = approval.answers();
        let names: Vec<&str> = options.iter().map(|o| o.name.as_str()).collect();
        assert_eq!((names, long), (vec!["No", "Always", "Yes"], false));
        assert_eq!(approval.heading(), "The agent asks for your approval");
        approval
            .options
            .push(choice("Yes, and allow every other command too", "allow_always"));
        assert!(approval.answers().1);
        approval.tool = "Run ls".into();
        assert_eq!(approval.heading(), "Run ls");
    }
}
