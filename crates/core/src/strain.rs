use serde::{Deserialize, Serialize};

/// Something the computer runs short of.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Strain {
    pub id: String,
    pub text: String,
    pub about: String,
}

fn hidden(quiet: &str) -> impl Iterator<Item = (&str, u64)> {
    quiet
        .split(';')
        .filter_map(|one| one.split_once('='))
        .filter_map(|(id, until)| Some((id, until.parse().ok()?)))
}

/// `quiet` with another strain hidden until then, or until it is over when `until` is 0.
#[must_use]
pub fn hide(quiet: &str, id: &str, until: u64) -> String {
    let others = hidden(quiet).filter(|(other, _)| *other != id);
    let all: Vec<String> = others
        .chain([(id, until)])
        .map(|(id, until)| format!("{id}={until}"))
        .collect();
    all.join(";")
}

/// What of `quiet` still counts.
#[must_use]
pub fn still(quiet: &str, strains: &[Strain], now: u64) -> String {
    let counts = |(id, until): &(&str, u64)| *until > now || (*until == 0 && strains.iter().any(|s| s.id == *id));
    let all = hidden(quiet).filter(counts);
    all.map(|(id, until)| format!("{id}={until}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// The strains to show.
#[must_use]
pub fn shown(quiet: &str, strains: &[Strain], now: u64) -> Vec<Strain> {
    let quiet = still(quiet, strains, now);
    let loud = |s: &&Strain| hidden(&quiet).all(|(id, _)| id != s.id);
    strains.iter().filter(loud).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_strain_shows_again_in_time_or_when_it_returns() {
        let strain = |id: &str| Strain {
            id: id.into(),
            ..Strain::default()
        };
        let both = [strain("disk"), strain("memory")];
        let names = |quiet: &str, now| -> Vec<String> { shown(quiet, &both, now).into_iter().map(|s| s.id).collect() };
        assert_eq!(names("", 5), ["disk", "memory"]);
        let quiet = hide(&hide("", "disk", 0), "memory", 100);
        assert_eq!(names(&quiet, 5), Vec::<String>::new());
        assert_eq!(names(&quiet, 100), ["memory"]);
        assert_eq!(still(&quiet, &both[1..], 5), "memory=100");
        assert_eq!(hide(&quiet, "memory", 0), "disk=0;memory=0");
    }
}
