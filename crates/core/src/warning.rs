use serde::{Deserialize, Serialize};

use crate::menu;

/// Something that went wrong beside the threads. Its id stays while it lasts and is a new one when it comes back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Warning {
    pub id: String,
    /// Such as `Air is almost full`.
    pub text: String,
    pub about: String,
    /// The page a tap opens. It says the same as long as it lasts.
    pub place: String,
}

const KNOWN: usize = 100;

fn ids(seen: &str) -> impl Iterator<Item = &str> {
    seen.lines().filter(|id| !id.is_empty())
}

/// The warnings that this app did not show yet, where `seen` is what [`remember`] answered last.
#[must_use]
pub fn fresh(seen: &str, warnings: &[Warning]) -> Vec<Warning> {
    let new = |w: &&Warning| ids(seen).all(|id| id != w.id);
    warnings.iter().filter(new).cloned().collect()
}

/// `seen` with these warnings, for the app to keep. One of `all`, that still lasts, stays known; one that is over does for a long time.
#[must_use]
pub fn remember(seen: &str, shown: &[Warning], all: &[Warning]) -> String {
    let is_in = |some: &[Warning], id: &str| some.iter().any(|w| w.id == id);
    let before = ids(seen).filter(|id| !is_in(shown, id));
    let (last, over): (Vec<&str>, Vec<&str>) = before.partition(|id| is_in(all, id));
    let from = (over.len() + last.len() + shown.len()).saturating_sub(KNOWN);
    let now = shown.iter().map(|w| w.id.as_str());
    let kept = over.into_iter().skip(from).chain(last).chain(now);
    kept.collect::<Vec<_>>().join("\n")
}

/// What the row of the settings says that leads to this page, as long as something is wrong on a page below it.
#[must_use]
pub fn below(place: &str, warnings: &[Warning]) -> Option<String> {
    let stop = menu::stop(place)?;
    let mut own = warnings.iter().filter(|w| stop.covers(&w.place));
    let first = own.next()?.text.clone();
    Some(match own.count() {
        0 => first,
        more => format!("{first}, and {more} more"),
    })
}

const SEEN: u32 = 2;
const LONG: u32 = 6;

/// What a second did to a warning that an app shows. Once it was seen, it is not shown again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Second {
    Stays,
    Seen,
    Over,
}

/// A warning on the screen. Only the seconds count in which the person can see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub warning: Warning,
    seconds: u32,
}

impl Shown {
    #[must_use]
    pub const fn new(warning: Warning) -> Self {
        Self { warning, seconds: 0 }
    }

    /// Let a second pass; `clear`: nothing covers it and the window is in front.
    pub fn second(&mut self, clear: bool) -> Second {
        if !clear {
            return Second::Stays;
        }
        self.seconds += 1;
        match self.seconds {
            SEEN => Second::Seen,
            s if s >= LONG => Second::Over,
            _ => Second::Stays,
        }
    }

    /// The same with the words it has now; none when it is over.
    #[must_use]
    pub fn still(self, warnings: &[Warning]) -> Option<Self> {
        let warning = warnings.iter().find(|w| w.id == self.warning.id)?.clone();
        Some(Self { warning, ..self })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Snapshot};

    fn warning(id: &str) -> Warning {
        Warning {
            id: id.into(),
            ..Warning::default()
        }
    }

    #[test]
    fn an_app_shows_each_warning_once_and_again_only_under_a_new_id() {
        let (one, two) = (warning("disk 1"), warning("disk 2"));
        let both = [one.clone(), two.clone()];
        assert_eq!(fresh("", &both), both);
        let seen = remember("", std::slice::from_ref(&one), &both);
        assert_eq!(fresh(&seen, &both), both[1..]);
        let seen = remember(&seen, &[two], &both);
        assert_eq!(fresh(&seen, &both), []);
        assert_eq!(remember(&seen, &[one], &[]), "disk 2\ndisk 1");
    }

    #[test]
    fn a_warning_counts_only_the_seconds_in_which_it_can_be_seen() {
        use Second::{Over, Seen, Stays};
        let mut shown = Shown::new(warning("disk 1"));
        let mut pass = |all: &[bool]| all.iter().map(|clear| shown.second(*clear)).collect::<Vec<_>>();
        assert_eq!(pass(&[false; 60]), [Stays; 60]);
        assert_eq!(pass(&[true, false, true]), [Stays, Stays, Seen]);
        assert_eq!(
            pass(&[true, true, false, true, true]),
            [Stays, Stays, Stays, Stays, Over]
        );
    }

    #[test]
    fn a_warning_that_is_over_goes_and_one_that_lasts_says_what_is_so_now() {
        let shown = Shown::new(warning("disk 1"));
        let less = Warning {
            about: "3 GB left".into(),
            ..warning("disk 1")
        };
        let still = shown.clone().still(&[warning("disk 2"), less.clone()]);
        assert_eq!(still.map(|s| s.warning), Some(less));
        assert_eq!(shown.still(&[warning("disk 2")]), None);
    }

    #[test]
    fn the_row_of_the_settings_that_leads_there_says_what_is_wrong_as_long_as_it_lasts() {
        let at = |text: &str, place: &str| Warning {
            text: text.into(),
            place: place.into(),
            ..Warning::default()
        };
        let mut all = vec![at("Air is almost full", "computer/a1")];
        assert_eq!(below("machines", &all).as_deref(), Some("Air is almost full"));
        assert_eq!((below("more", &all), below("agents", &all)), (None, None));
        all.extend([
            at("Mini is almost full", "machine/"),
            at("It could not be read", "control"),
        ]);
        assert_eq!(
            below("machines", &all).as_deref(),
            Some("Air is almost full, and 1 more")
        );
        assert_eq!(below("more", &all).as_deref(), Some("It could not be read"));
        assert_eq!(below("control", &all).as_deref(), Some("It could not be read"));
        assert_eq!((below("machines", &[]), below("nowhere", &all)), (None, None));
    }

    #[test]
    fn what_an_app_keeps_stays_short_and_loses_the_oldest_first() {
        let kept = (0..300).fold(String::new(), |seen, n| {
            remember(&seen, &[warning(&n.to_string())], &[])
        });
        assert_eq!(kept.lines().count(), KNOWN);
        assert_eq!(fresh(&kept, &[warning("299"), warning("0")]), [warning("0")]);
        let many: Vec<Warning> = (0..150).map(|n| warning(&n.to_string())).collect();
        assert_eq!(fresh(&remember(&kept, &many, &many), &many), []);
        let lasts = warning("disk 1");
        let seen = (0..300).fold(remember("", std::slice::from_ref(&lasts), &[]), |seen, n| {
            remember(&seen, &[warning(&n.to_string())], std::slice::from_ref(&lasts))
        });
        assert_eq!((seen.lines().count(), fresh(&seen, &[lasts])), (KNOWN, Vec::new()));
    }

    #[test]
    fn what_an_older_service_says_of_home_is_left_out_and_the_rest_is_read() {
        let old = r#"{"host": "h", "version": "1", "projects": [], "threads": [{"id": "t", "title": "Lamp"}],
            "agents": [], "defaults": {"access": "ask", "worktree": false},
            "home": {"headline": {"text": "All good"}, "cards": [{"about": "atlas"}]}}"#;
        let snapshot: Snapshot = serde_json::from_str(old).unwrap();
        assert_eq!(
            (snapshot.threads[0].title.as_str(), snapshot.warnings),
            ("Lamp", Vec::new())
        );
        let event = r#"{"event": "home", "home": {"headline": {"text": "All good"}}}"#;
        assert!(serde_json::from_str::<Event>(event).is_err(), "a client passes over it");
    }
}
