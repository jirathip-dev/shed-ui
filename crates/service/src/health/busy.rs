use serde::{Deserialize, Serialize};
use shed_ui_core::fmt;

const CALM: u64 = 600;

/// A time in which the computer had more work than it can do at once. A short dip does not end it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stretch {
    pub since: u64,
    last: u64,
    most: f64,
}

impl Stretch {
    fn over(self, at: u64) -> bool {
        at.saturating_sub(self.last) >= CALM
    }

    pub fn told(self) -> String {
        let long = self.last.saturating_sub(self.since);
        let long = if long < 60 {
            "less than a minute".to_owned()
        } else {
            fmt::duration(long)
        };
        let most = self.most;
        format!("The computer was overloaded for {long}, with up to {most:.0} tasks waiting for each processor")
    }
}

/// Go on with the stretch that runs, or begin one, and return the one that ended.
pub fn mind(stretch: &mut Option<Stretch>, load: Option<f64>, at: u64) -> Option<Stretch> {
    let ended = stretch.take_if(|s| s.over(at));
    if let Some(load) = load {
        let now = stretch.get_or_insert(Stretch {
            since: at,
            last: at,
            most: load,
        });
        (now.last, now.most) = (at, now.most.max(load));
    }
    ended
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dip_does_not_end_it_and_a_calm_time_does() {
        let mut stretch = None;
        let minutes = [Some(5.), None, Some(9.), None, None, Some(6.), None];
        let feel = |stretch: &mut _, load, minute: u64| mind(stretch, load, minute * 60);
        for (load, minute) in minutes.into_iter().zip(1_u64..) {
            assert_eq!(feel(&mut stretch, load, minute), None);
        }
        assert_eq!(stretch.map(|s| s.since), Some(60));
        assert_eq!(feel(&mut stretch, None, 15), None);
        let told = feel(&mut stretch, None, 16).map(Stretch::told);
        let said = "The computer was overloaded for 5m 0s, with up to 9 tasks waiting for each processor";
        assert_eq!((told.as_deref(), stretch), (Some(said), None));
        assert_eq!(feel(&mut stretch, None, 17), None);
    }

    #[test]
    fn a_computer_that_slept_begins_a_new_one() {
        let mut stretch = None;
        assert_eq!(mind(&mut stretch, Some(5.), 60), None);
        let ended = mind(&mut stretch, Some(7.), 9_000).map(Stretch::told);
        assert!(ended.is_some_and(|told| told.contains("less than a minute, with up to 5 ")));
        assert_eq!(stretch.map(|s| s.since), Some(9_000));
    }
}
