use serde::{Deserialize, Serialize};

use crate::diff::{Kind, Line};
use crate::page::Action;

/// A change to read, with what was said on its lines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Patch {
    pub text: String,
    pub marks: Vec<Remark>,
    /// The files the person is done with.
    pub seen: Vec<String>,
    /// The files that changed after the person was done with them.
    pub stale: Vec<String>,
    /// What pressing a line does, once [`Action::on_line`] says which.
    pub line: Option<Action>,
    /// What marks a file as seen or not, once [`Action::on_file`] says which.
    pub file: Option<Action>,
}

/// Something said on a line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Remark {
    pub path: String,
    pub line: u32,
    /// The line counts in the file as it was before.
    pub old: bool,
    pub by: String,
    pub side: String,
    pub text: String,
    /// Only this person sees it yet.
    pub draft: bool,
    pub actions: Vec<Action>,
}

impl Remark {
    /// Whether it is about this line of this file.
    #[must_use]
    pub fn is_on(&self, path: &str, line: &Line) -> bool {
        let (at, other) = if self.old {
            (line.old, Kind::Added)
        } else {
            (line.new, Kind::Removed)
        };
        line.kind != other && at == Some(self.line) && self.path == path
    }
}

impl Action {
    #[must_use]
    pub fn on_file(self, path: &str) -> Self {
        self.arg("path", path)
    }

    #[must_use]
    pub fn on_line(self, path: &str, line: &Line) -> Self {
        let number = |n: Option<u32>| n.map_or_else(String::new, |n| n.to_string());
        self.on_file(path)
            .arg("old", number(line.old))
            .arg("new", number(line.new))
            .arg("code", &line.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_on_one_side_of_a_change() {
        let files = crate::diff::parse("diff --git a/a b/a\n@@ -4,2 +4,2 @@\n same\n-old\n+new\n");
        let lines = &files[0].lines;
        let on = |line, old| {
            let mark = Remark {
                path: "a".into(),
                line,
                old,
                ..Remark::default()
            };
            let texts = lines.iter().filter(|l| mark.is_on("a", l)).map(|l| l.text.as_str());
            texts.collect::<Vec<_>>()
        };
        assert_eq!((on(5, true), on(5, false)), (vec!["old"], vec!["new"]));
        assert_eq!((on(4, true), on(4, false)), (vec!["same"], vec!["same"]));
        assert_eq!(on(9, false), Vec::<&str>::new());
        let act = Action::new("Say", "say").on_line("a", &lines[2]);
        let said: Vec<&str> = act.args.iter().map(|a| a.value.as_str()).collect();
        assert_eq!(said, ["a", "5", "", "old"]);
    }
}
