use serde_json::Value;

use crate::pages::Args;
use crate::{Error, fail};

const TRACKERS: &str = "shed-ui no longer works with issue trackers such as Linear and Jira. Nothing was done. Ask the \
    person where this belongs";
const WORKFLOWS: &str =
    "shed-ui no longer runs workflows. Nothing was saved. Open the form again and give the task a prompt";
const REMOVED: [(&str, &str, &str); 4] = [
    ("issue_new", "group", TRACKERS),
    ("issue_comment", "customer", TRACKERS),
    ("issue.comment", "open", TRACKERS),
    ("schedule.save", "workflow", WORKFLOWS),
];

fn refuse(what: &str, given: impl Fn(&str) -> bool) -> Result<(), Error> {
    let found = REMOVED.iter().find(|(of, name, _)| *of == what && given(name));
    found.map_or(Ok(()), |(_, name, why)| fail(format!("{why} ({name})")))
}

/// Refuse a tool that gets what only versions before this one took, so that it does not do something else instead.
pub fn refuse_tool(tool: &str, given: &Value) -> Result<(), Error> {
    refuse(tool, |name| given.get(name).is_some_and(|v| !v.is_null()))
}

/// The same for the action of a page.
pub fn refuse_act(act: &str, args: &Args) -> Result<(), Error> {
    if act.starts_with("issue.") && args.get("project").contains("//") {
        return fail(TRACKERS);
    }
    refuse(act, |name| !args.get(name).is_empty())
}

/// Whether this has the form of the key of a tracker's issue, such as ENG-12.
pub fn is_key(word: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || c == '_';
    word.rsplit_once('-').is_some_and(|(group, number)| {
        let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
        digits && !group.is_empty() && group.chars().all(fits)
    })
}

/// Why no issue has this name: it is one of a tracker, or else what `why` says.
pub fn no_issue(said: &str, why: &str) -> Error {
    let mut words = said.trim_start_matches('#').split(['/', '?', '#']);
    let of_tracker = if said.contains("://") {
        words.any(|w| matches!(w, "issue" | "browse")) && words.next().is_some_and(is_key)
    } else {
        words.next().is_some_and(is_key)
    };
    Error(if of_tracker { TRACKERS } else { why }.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_name_of_a_trackers_issue_is_told_from_a_wrong_one() {
        let of_tracker = |said: &str| no_issue(said, "no").0 == TRACKERS;
        for said in [
            "ENG-12",
            "#eng-12",
            "A1_B-7",
            "https://linear.app/acme/issue/ENG-12/slow-login",
            "https://acme.atlassian.net/browse/WEB-3?x=1",
        ] {
            assert!(of_tracker(said), "{said}");
        }
        for said in ["", "ENG-", "-12", "soon", "a/b-1", "https://example.com/o/app-2/issues"] {
            assert!(!of_tracker(said), "{said}");
        }
    }
}
