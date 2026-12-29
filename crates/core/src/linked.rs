use serde::{Deserialize, Serialize};

use crate::model::{Thread, unset};
use crate::place::pull_place;

/// What kind of thing a thread is linked to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tie {
    Pull,
    Issue,
    #[default]
    Site,
}

/// A pull request, an issue or a page that belongs to a thread's work, besides its own pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Linked {
    pub link: String,
    /// The page here that shows it.
    #[serde(skip_serializing_if = "unset")]
    pub place: Option<String>,
    pub kind: Tie,
    pub title: String,
    /// `open`, `merged` or `closed`, as it was last looked up.
    #[serde(skip_serializing_if = "unset")]
    pub state: Option<String>,
    /// When it was merged, as far as that was seen here.
    #[serde(skip_serializing_if = "unset")]
    pub merged: Option<u64>,
}

impl Linked {
    /// Whether an address leads to it. What stands after the path of a page counts.
    #[must_use]
    pub fn is_at(&self, link: &str) -> bool {
        let plain = |link: &str| link.trim_end_matches('/').to_lowercase();
        match self.kind {
            Tie::Pull | Tie::Issue => same_item(&self.link, link),
            Tie::Site => plain(&self.link) == plain(link),
        }
    }

    /// Whether it still waits for something.
    #[must_use]
    pub fn open(&self) -> bool {
        self.state.as_deref() == Some("open")
    }

    /// Its number or key and its title.
    #[must_use]
    pub fn called(&self) -> String {
        let last = self.place.as_deref().and_then(|p| p.rsplit('/').next());
        match last {
            Some(n) if n.bytes().all(|b| b.is_ascii_digit()) => format!("#{n} {}", self.title),
            Some(key) => format!("{key} {}", self.title),
            None => self.title.clone(),
        }
    }
}

/// A pull request of a thread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pull {
    /// Such as `#212`.
    pub name: String,
    pub title: String,
    pub link: String,
    pub place: Option<String>,
    /// `open`, `merged` or `closed`, once it was looked up.
    pub state: Option<String>,
    pub merged: Option<u64>,
}

/// What a row shows of a thread's pull requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pulls {
    /// Such as `#212` for one, or `+6` for several.
    pub text: String,
    pub count: u32,
    /// The state to colour it by: an open one counts more than a merged one, and that more than a closed one.
    pub state: Option<String>,
}

fn bare(link: &str) -> &str {
    let link = link.split(['?', '#']).next().unwrap_or(link);
    link.trim_end_matches('/')
}

/// Whether two addresses lead to the same pull request or issue, on whatever part of it.
#[must_use]
pub fn same_item(one: &str, other: &str) -> bool {
    bare(one).eq_ignore_ascii_case(bare(other))
}

/// What two addresses of the same pull request or issue have in common.
#[must_use]
pub fn item(link: &str) -> String {
    bare(link).to_ascii_lowercase()
}

fn number(link: &str) -> String {
    let mut parts = bare(link).rsplit('/');
    let number = parts.find(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    number.map_or_else(|| "Pull request".to_owned(), |n| format!("#{n}"))
}

impl Thread {
    /// Its own pull request, then the linked ones, each once.
    #[must_use]
    pub fn pulls(&self) -> Vec<Pull> {
        let own = self.pull_request.iter().map(|link| Pull {
            name: number(link),
            title: self.title.clone(),
            link: link.clone(),
            place: pull_place(self, None),
            state: self.pull_state.clone(),
            merged: self.merged,
        });
        let linked = self.linked.iter().filter(|l| l.kind == Tie::Pull).map(|l| Pull {
            name: number(&l.link),
            title: l.title.clone(),
            link: l.link.clone(),
            place: l.place.clone(),
            state: l.state.clone(),
            merged: l.merged,
        });
        let mut all: Vec<Pull> = Vec::new();
        for pull in own.chain(linked) {
            if !all.iter().any(|have| same_item(&have.link, &pull.link)) {
                all.push(pull);
            }
        }
        all
    }

    /// What its row shows of them; none: it has no pull request.
    #[must_use]
    pub fn pulled(&self) -> Option<Pulls> {
        let all = self.pulls();
        let first = all.first()?;
        let text = if all.len() == 1 {
            first.name.clone()
        } else {
            format!("+{}", all.len())
        };
        let has = |state: &&str| all.iter().any(|p| p.state.as_deref() == Some(state));
        let state = ["open", "merged", "closed"].into_iter().find(has);
        Some(Pulls {
            text,
            count: u32::try_from(all.len()).unwrap_or(u32::MAX),
            state: state.map(str::to_owned),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_counts_each_pull_request_once_and_an_open_one_gives_the_colour() {
        let linked = |kind, link: &str, state: &str| Linked {
            link: link.into(),
            kind,
            state: Some(state.into()),
            title: "Other".into(),
            ..Linked::default()
        };
        let mut thread = Thread {
            title: "Dark mode".into(),
            project: Some("p".into()),
            pull_request: Some("https://example.com/o/r/pull/212".into()),
            linked: vec![linked(Tie::Issue, "https://example.com/o/r/issues/3", "open")],
            ..Thread::default()
        };
        let shows = |t: &Thread| t.pulled().map(|p| (p.text, p.count, p.state));
        let of = |text: &str, count, state: Option<&str>| Some((text.to_owned(), count, state.map(str::to_owned)));
        assert_eq!(shows(&Thread::default()), None);
        assert_eq!(shows(&thread), of("#212", 1, None));
        thread.pull_state = Some("merged".into());
        assert_eq!(shows(&thread), of("#212", 1, Some("merged")));
        let own_again = linked(Tie::Pull, "https://Example.com/o/r/pull/212/", "merged");
        let closed = linked(Tie::Pull, "https://example.com/o/r/pull/7", "closed");
        thread.linked.extend([own_again, closed.clone(), closed]);
        assert_eq!(shows(&thread), of("+2", 2, Some("merged")));
        let open = linked(Tie::Pull, "https://example.com/o/x/-/merge_requests/9?tab=1", "open");
        thread.linked.push(open);
        assert_eq!(shows(&thread), of("+3", 3, Some("open")));
        let all = thread.pulls();
        let names: Vec<&str> = all.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["#212", "#7", "#9"]);
        assert_eq!(
            (all[0].title.as_str(), all[0].place.as_deref()),
            ("Dark mode", Some("pull/p/212"))
        );
    }

    #[test]
    fn a_linked_thing_is_called_by_its_number_or_key() {
        let of = |place: Option<&str>| {
            let place = place.map(str::to_owned);
            let title = "Slow".into();
            let linked = Linked {
                place,
                title,
                ..Linked::default()
            };
            linked.called()
        };
        assert_eq!(of(Some("pull/p/7")), "#7 Slow");
        assert_eq!(of(Some("issue/p/ENG-4")), "ENG-4 Slow");
        assert_eq!(of(None), "Slow");
    }
}
