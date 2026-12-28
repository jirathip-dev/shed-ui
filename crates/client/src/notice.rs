use std::collections::BTreeMap;
use std::time::Duration;

use crate::RETRY;

const EVERY: Duration = Duration::from_secs(20);

/// Which threads the service was told of that the person writes to them, and until when each word counts.
#[derive(Debug, Default)]
pub struct Notice {
    told: BTreeMap<String, (u64, Duration)>,
    last: u64,
    charge: u64,
}

impl Notice {
    /// Whether to tell it now, with a number for that. It counts as told then, as long as `charge` stays the same.
    pub fn due(&mut self, thread: &str, charge: u64, now: Duration) -> Option<u64> {
        if self.charge != charge {
            self.told.clear();
            self.charge = charge;
        }
        if self.told.get(thread).is_some_and(|(_, until)| now < *until) {
            return None;
        }
        self.last += 1;
        self.told.insert(thread.to_owned(), (self.last, now + EVERY));
        Some(self.last)
    }

    /// Note that the word with this number got to nobody, so it is said again after a moment. A later one still counts.
    pub fn lost(&mut self, thread: &str, number: u64, now: Duration) {
        if let Some((last, until)) = self.told.get_mut(thread)
            && *last == number
        {
            *until = now + RETRY;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn each_thread_is_told_of_at_once_and_then_every_twenty_seconds() {
        let mut notice = Notice::default();
        let mut told = |thread, seconds| notice.due(thread, 1, at(seconds)).is_some();
        assert_eq!([told("a", 5), told("b", 6), told("a", 24)], [true, true, false]);
        assert_eq!([told("a", 25), told("b", 25), told("a", 44)], [true, false, false]);
    }

    #[test]
    fn another_control_thread_forgets_what_was_told() {
        let mut notice = Notice::default();
        let told = [1, 1, 2, 2].map(|charge| notice.due("a", charge, at(5)).is_some());
        assert_eq!(told, [true, false, true, false]);
    }

    #[test]
    fn a_word_that_got_to_nobody_waits_a_moment_and_takes_back_only_itself() {
        let mut notice = Notice::default();
        let first = notice.due("a", 1, at(5)).unwrap();
        notice.lost("a", first, at(6));
        let soon = at(6) + RETRY;
        assert_eq!(notice.due("a", 1, at(7)), None);
        assert!(notice.due("a", 1, soon).is_some());
        notice.lost("a", first, soon);
        assert_eq!(notice.due("a", 1, soon + at(19)), None);
    }
}
