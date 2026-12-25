use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use shed_ui_core::diff::{self, File, Kind, Line};

use crate::{Error, fail};

const PART_LINES: usize = 60;
const MISS: u32 = 5;

/// One place in a change worth stopping at.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    pub title: String,
    pub text: String,
    /// Why a person should look closely here, or nothing.
    pub look: String,
    pub parts: Vec<Part>,
    pub files: Vec<Touched>,
    pub questions: Vec<String>,
}

/// Some lines of the change, as a diff of their own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub about: String,
    pub diff: String,
}

/// A file that belongs to a stop.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Touched {
    pub path: String,
    pub about: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Said {
    stops: Vec<SaidStop>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SaidStop {
    title: String,
    text: String,
    look: Option<String>,
    parts: Vec<Range>,
    files: Vec<Touched>,
    questions: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Range {
    path: String,
    from: u32,
    to: u32,
    old: bool,
    about: String,
}

/// What the agent is told to answer with.
pub const SHAPE: &str = r#"{"stops": [{
  "title": "a few words",
  "text": "Markdown: what changes here, why, and how it connects to the stops before it",
  "look": "what a person has to judge here, or null",
  "parts": [{"path": "src/a.rs", "from": 10, "to": 24, "old": false, "about": "what these lines do"}],
  "files": [{"path": "src/b.rs", "about": "one line"}],
  "questions": ["a question worth asking the author"]
}]}"#;

fn header(lines: &[&Line]) -> String {
    let count = |kind| lines.iter().filter(|l| l.kind != kind).count();
    let old = lines.iter().find_map(|l| l.old).unwrap_or(0);
    let new = lines.iter().find_map(|l| l.new).unwrap_or(0);
    format!("@@ -{old},{} +{new},{} @@", count(Kind::Added), count(Kind::Removed))
}

fn near(file: &File, range: &Range) -> Option<String> {
    cut(file, range, 0).or_else(|| cut(file, range, MISS))
}

fn cut(file: &File, range: &Range, more: u32) -> Option<String> {
    let from = range.from.min(range.to).saturating_sub(more);
    let to = range.from.max(range.to).saturating_add(more);
    let (mut next, mut room) = (0_u32, PART_LINES);
    let mut runs: Vec<Vec<&Line>> = vec![Vec::new()];
    for line in &file.lines {
        if line.kind == Kind::Hunk {
            runs.push(Vec::new());
            continue;
        }
        let own = if range.old { line.old } else { line.new };
        let at = own.unwrap_or(next);
        next = at.saturating_add(u32::from(own.is_some()));
        if (from..=to).contains(&at) && room > 0 {
            room = room.saturating_sub(1);
            runs.last_mut()?.push(line);
        }
    }
    runs.retain(|r| r.iter().any(|l| l.kind != Kind::Same));
    if runs.is_empty() {
        return None;
    }
    let mut out = format!("diff --git a/{0} b/{0}\n", file.path);
    for run in runs {
        writeln!(out, "{}", header(&run)).ok()?;
        for line in run {
            let sign = match line.kind {
                Kind::Added => '+',
                Kind::Removed => '-',
                Kind::Same | Kind::Hunk => ' ',
            };
            writeln!(out, "{sign}{}", line.text).ok()?;
        }
    }
    Some(out)
}

impl SaidStop {
    fn checked(self, files: &[File]) -> Stop {
        let known = |path: &str| files.iter().find(|f| f.path == path);
        let part = |range: &Range| {
            Some(Part {
                about: range.about.trim().to_owned(),
                diff: near(known(&range.path)?, range)?,
            })
        };
        let mut touched: Vec<Touched> = self.files.into_iter().filter(|f| known(&f.path).is_some()).collect();
        for range in self.parts.iter().filter(|r| known(&r.path).is_some()) {
            if touched.iter().all(|f| f.path != range.path) {
                touched.push(Touched {
                    path: range.path.clone(),
                    ..Touched::default()
                });
            }
        }
        Stop {
            title: self.title.trim().to_owned(),
            text: self.text.trim().to_owned(),
            look: self.look.unwrap_or_default().trim().to_owned(),
            parts: self.parts.iter().filter_map(part).collect(),
            files: touched,
            questions: self.questions.into_iter().filter(|q| !q.trim().is_empty()).collect(),
        }
    }
}

/// The stops an agent answered with, kept to what the change really holds. Files it left out come last.
pub fn stops(answer: &str, change: &str) -> Result<Vec<Stop>, Error> {
    let json = answer.find('{').zip(answer.rfind('}'));
    let json = json.and_then(|(from, to)| answer.get(from..=to));
    let Some(Ok(said)) = json.map(serde_json::from_str::<Said>) else {
        return fail("The agent did not answer with a guide. Try again, or pick another agent");
    };
    let files = diff::parse(change);
    let mut stops: Vec<Stop> = said.stops.into_iter().map(|s| s.checked(&files)).collect();
    stops.retain(|s| !s.title.is_empty() && (!s.text.is_empty() || !s.files.is_empty()));
    if stops.is_empty() {
        return fail("The agent found nothing to stop at. Try again, or pick another agent");
    }
    let named: BTreeSet<&str> = stops.iter().flat_map(|s| &s.files).map(|f| f.path.as_str()).collect();
    let left = files.iter().filter(|f| !named.contains(f.path.as_str()));
    let left: Vec<Touched> = left
        .map(|f| Touched {
            path: f.path.clone(),
            about: format!("+{} −{}", f.additions, f.deletions),
        })
        .collect();
    if !left.is_empty() {
        stops.push(Stop {
            title: "Everything else".into(),
            text: "The guide does not name these files.".into(),
            files: left,
            ..Stop::default()
        });
    }
    Ok(stops)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHANGE: &str = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,4 +1,4 @@\n one\n-two\n+TWO\n three\n four\n\
                          @@ -20,2 +20,3 @@\n x\n+y\n z\ndiff --git a/b.rs b/b.rs\n--- a/b.rs\n+++ b/b.rs\n@@ -1 +0,0 @@\n-gone\n";

    fn guide(stops: &str) -> Result<Vec<Stop>, Error> {
        super::stops(&format!("Here it is:\n```json\n{{\"stops\": [{stops}]}}\n```"), CHANGE)
    }

    #[test]
    fn a_part_holds_only_its_lines_and_can_be_read_again_as_a_diff() {
        let found = guide(
            r#"{"title": "T", "text": "x", "parts": [{"path": "a.rs", "from": 2, "to": 21, "about": " why "},
            {"path": "b.rs", "from": 1, "to": 1, "old": true}, {"path": "a.rs", "from": 10, "to": 12}, {"path": "c.rs", "from": 1, "to": 9}]}"#,
        )
        .unwrap();
        assert_eq!((found.len(), found[0].parts.len()), (1, 2));
        assert_eq!(found[0].parts[0].about, "why");
        assert_eq!(
            found[0].parts[0].diff,
            "diff --git a/a.rs b/a.rs\n@@ -2,3 +2,3 @@\n-two\n+TWO\n three\n four\n@@ -20,1 +20,2 @@\n x\n+y\n"
        );
        let again = diff::parse(&found[0].parts[1].diff);
        assert_eq!((again[0].path.as_str(), again[0].deletions), ("b.rs", 1));
    }

    #[test]
    fn a_part_that_just_misses_the_change_is_widened() {
        let found = guide(r#"{"title": "T", "text": "x", "parts": [{"path": "a.rs", "from": 23, "to": 24}]}"#).unwrap();
        assert!(found[0].parts[0].diff.contains("+y"));
    }

    #[test]
    fn files_the_agent_left_out_come_last_and_made_up_ones_are_dropped() {
        let found =
            guide(r#"{"title": "T", "look": null, "files": [{"path": "a.rs"}, {"path": "made-up.rs"}]}"#).unwrap();
        let files = |at: usize| found[at].files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>();
        assert_eq!((found.len(), files(0), files(1)), (2, vec!["a.rs"], vec!["b.rs"]));
        assert_eq!(found[1].title, "Everything else");
    }

    #[test]
    fn an_answer_without_a_guide_is_refused() {
        assert!(guide("").is_err());
        assert!(super::stops("I could not read it", CHANGE).is_err());
        assert!(super::stops("} {", CHANGE).is_err());
    }
}
