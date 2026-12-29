use std::sync::LazyLock;

use crate::page::{Glyph, Part, Stop};
use crate::stops::STOPS;

const PAGES: &str = "Pages";
const REST: &str = "more";

fn listed(fits: fn(&Stop) -> bool) -> Vec<Stop> {
    let mut all: Vec<_> = STOPS.iter().filter(|(_, s)| fits(s)).collect();
    all.sort_by_key(|(rank, s)| (*rank, s.name));
    all.into_iter().map(|(_, s)| s.clone()).collect()
}

/// The pages beside the threads, which are the first part of More.
pub static MAIN: LazyLock<Vec<Stop>> = LazyLock::new(|| listed(|s| s.more && s.group == PAGES));

/// The settings the service holds, in menu order. The last one leads to More.
pub static SETTINGS: LazyLock<Vec<Stop>> = LazyLock::new(|| listed(|s| !s.more));

/// All that is under More, in menu order.
pub static MORE: LazyLock<Vec<Stop>> = LazyLock::new(|| listed(|s| s.more));

/// A page that a search found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub name: &'static str,
    /// Where it is; empty for the pages beside the threads.
    pub within: &'static str,
    pub about: &'static str,
    pub glyph: Glyph,
    pub place: &'static str,
}

fn says(query: &str, texts: &[&str]) -> bool {
    let all = texts.join(" ").to_lowercase();
    query.to_lowercase().split_whitespace().all(|word| all.contains(word))
}

fn head(place: &str) -> &str {
    match place.split('/').next().unwrap_or(place) {
        "computer" | "far" => "machines",
        "tasks" | "log" => "diagnostics",
        "scratch" => "storage",
        "writing" => "writer",
        head => head,
    }
}

impl Stop {
    /// Whether a search finds it, by its name, its group or what it is for.
    #[must_use]
    pub fn hears(&self, query: &str) -> bool {
        let (part, words) = self.parts.first().map_or_default(|p| (p.name, p.words));
        says(query, &[self.group, self.name, self.about, self.words, part, words])
    }

    fn found(&'static self, query: &str) -> Vec<Found> {
        let one = |name, within, about, place| Found {
            name,
            within,
            about,
            glyph: self.glyph,
            place,
        };
        let within = match (self.more, self.group) {
            (_, PAGES) => "",
            (true, _) => "More",
            (false, _) => "Settings",
        };
        let own = self
            .hears(query)
            .then(|| one(self.name, within, self.about, self.place));
        let rest = self.parts.iter().skip(1);
        let rest = rest.filter(|p| says(query, &[self.group, p.name, p.words]));
        own.into_iter()
            .chain(rest.map(|p| one(p.name, self.name, "", p.place)))
            .collect()
    }

    /// Whether a page belongs to it, also one that is reached from it.
    #[must_use]
    pub fn covers(&self, place: &str) -> bool {
        let head = head(place);
        let ours = |own: &str| own == place || own == head || own.strip_suffix('s') == Some(head);
        ours(self.place) || self.parts.iter().any(|p| ours(p.place)) || (self.place == REST && settled(place).is_some())
    }
}

fn settled(place: &str) -> Option<&'static Stop> {
    MORE.iter().find(|s| s.group != PAGES && s.covers(place))
}

/// The pages of the menus that fit a search, those beside the threads first.
#[must_use]
pub fn find(query: &str) -> Vec<Found> {
    let rest = MORE.iter().filter(|s| s.group != PAGES);
    let all = MAIN.iter().chain(SETTINGS.iter()).chain(rest);
    all.flat_map(|s| s.found(query)).collect()
}

/// The entry of the settings, or below More, that opens with this page.
#[must_use]
pub fn stop(place: &str) -> Option<&'static Stop> {
    SETTINGS.iter().chain(MORE.iter()).find(|s| s.place == place)
}

/// The pages that share an entry with this one, itself among them.
#[must_use]
pub fn beside(place: &str) -> &'static [Part] {
    let own = |s: &&Stop| s.parts.iter().any(|p| p.place == place);
    SETTINGS.iter().chain(MORE.iter()).find(own).map_or(&[], |s| s.parts)
}

/// The list that leads to this page, when it is under More.
#[must_use]
pub fn above(place: &str) -> Option<&'static str> {
    let own = |s: &&Stop| s.group != PAGES && s.place == place;
    MORE.iter().find(own).map(|_| REST)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn groups(all: &[Stop]) -> Vec<&str> {
        let mut groups: Vec<_> = all.iter().map(|s| s.group).collect();
        groups.dedup();
        groups
    }

    fn owners(place: &str) -> Vec<&str> {
        let all = SETTINGS.iter().chain(MORE.iter());
        all.filter(|s| s.covers(place)).map(|s| s.place).collect()
    }

    #[test]
    fn every_page_is_in_a_group_or_under_more_and_groups_stay_together() {
        let all: Vec<_> = SETTINGS.iter().chain(MORE.iter()).collect();
        assert_eq!(all.len(), STOPS.len());
        assert!(STOPS.iter().all(|(_, s)| all.contains(&s)));
        assert!(all.iter().all(|s| !s.about.is_empty()));
        assert_eq!(groups(&SETTINGS), ["Computers", "Work", "Seldom needed"]);
        assert_eq!(groups(&MORE), ["Pages", "Set up", "This app"]);
        assert_eq!(SETTINGS.first().map(|s| s.place), Some("machines"));
        assert_eq!(MORE.get(..MAIN.len()), Some(MAIN.as_slice()));
        assert!(
            MAIN.iter()
                .map(|s| s.place)
                .eq(["pulls", "issues", "schedules", "usage"])
        );
    }

    #[test]
    fn a_search_finds_every_page_once() {
        let places = |query: &str| find(query).into_iter().map(|f| f.place).collect::<Vec<_>>();
        let mut all: Vec<&str> = Vec::new();
        for stop in SETTINGS.iter().chain(MORE.iter()) {
            let parts = stop.parts.iter().map(|p| (p.name, p.place));
            for (name, place) in parts.chain([(stop.name, stop.place)]) {
                let found = places(name).into_iter().filter(|p| *p == place).count();
                assert_eq!(found, 1, "{name}");
                all.push(place);
            }
            assert!(stop.parts.first().is_none_or(|p| p.place == stop.place));
        }
        let all: BTreeSet<_> = all.into_iter().collect();
        assert_eq!(places("").len(), all.len());
        assert!(
            places("")
                .into_iter()
                .eq(places("").into_iter().filter(|p| all.contains(p)))
        );
        assert_eq!(places("no such thing"), [""; 0]);
    }

    #[test]
    fn a_page_is_found_by_its_old_name_and_by_what_it_sets() {
        for (query, place) in [
            ("source control", "source"),
            ("diagnostics", "diagnostics"),
            ("agents' browser", "chrome"),
            ("speech", "speech"),
            ("1password", "secrets"),
            ("usage limit", "threads"),
            ("commit messages", "writer"),
            ("SSH", "machines"),
            ("web hook", "outside"),
        ] {
            assert!(find(query).iter().any(|f| f.place == place), "{query}");
        }
        let [found] = find("worktrees")[..] else { panic!() };
        assert_eq!(
            (found.name, found.within, found.place),
            ("Worktrees", "Projects", "worktrees")
        );
    }

    #[test]
    fn a_detail_page_belongs_to_its_list() {
        for (place, owner) in [
            ("pull/shop/4/files", &["pulls"][..]),
            ("usage/week", &["usage"]),
            ("account/claude/work", &["agents"]),
            ("source", &["projects"]),
            ("project/shop", &["projects"]),
            ("push", &["outside"]),
            ("far/x/1", &["machines"]),
            ("log/bad", &["more", "diagnostics"]),
            ("writing", &["more", "writer"]),
            ("scratch", &["more", "storage"]),
        ] {
            assert_eq!(owners(place), owner, "{place}");
        }
    }

    #[test]
    fn a_page_knows_its_neighbours_and_the_way_back() {
        let names = |place| beside(place).iter().map(|p| p.name).collect::<Vec<_>>();
        assert_eq!(names("accounts"), ["Agents", "Accounts"]);
        assert_eq!(names("source"), ["Projects", "Worktrees", "Sites"]);
        assert_eq!((names("machines"), names("projects/earlier")), (vec![], vec![]));
        assert_eq!(
            (above("storage"), above("pulls"), above("tools")),
            (Some("more"), None, None)
        );
    }
}
