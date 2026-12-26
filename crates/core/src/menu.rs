use std::sync::LazyLock;

use crate::page::Stop;
use crate::stops::STOPS;

fn listed(settings: bool) -> Vec<Stop> {
    let mut all: Vec<_> = STOPS.iter().filter(|(_, s)| s.group.is_empty() != settings).collect();
    all.sort_by_key(|(rank, s)| (*rank, s.name));
    all.into_iter().map(|(_, s)| s.clone()).collect()
}

/// The pages beside the threads, in menu order.
pub static MAIN: LazyLock<Vec<Stop>> = LazyLock::new(|| listed(false));

/// The settings the service holds, in menu order.
pub static SETTINGS: LazyLock<Vec<Stop>> = LazyLock::new(|| listed(true));

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{MAIN, SETTINGS};

    #[test]
    fn every_page_is_offered_once_and_groups_stay_together() {
        let all: Vec<_> = MAIN.iter().chain(SETTINGS.iter()).collect();
        let places: BTreeSet<_> = all.iter().map(|s| s.place).collect();
        assert_eq!(places.len(), all.len());
        let mut groups: Vec<_> = SETTINGS.iter().map(|s| s.group).collect();
        groups.dedup();
        assert_eq!(groups, ["Work", "Agents", "System"]);
        assert_eq!(MAIN[0].place, "pulls");
    }
}
