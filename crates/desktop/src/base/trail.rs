use crate::base::here::View;

const KEPT: usize = 60;

/// What the window showed, to go back and forward in.
#[derive(Debug, Default)]
pub struct Trail {
    all: Vec<View>,
    at: usize,
}

impl Trail {
    /// Something is shown now. What was ahead of it is forgotten, unless this is a step on the trail.
    pub fn visit(&mut self, view: &View) {
        if self.all.get(self.at) == Some(view) {
            return;
        }
        self.all.truncate(self.at.saturating_add(1));
        if self.all.len() >= KEPT {
            self.all.remove(0);
        }
        self.all.push(view.clone());
        self.at = self.all.len().saturating_sub(1);
    }

    /// The nearest place before or after this one that is still there.
    pub fn step(&mut self, back: bool, there: impl Fn(&View) -> bool) -> Option<View> {
        let now = self.all.get(self.at).cloned();
        let fits = |(_, view): &(usize, &View)| Some(*view) != now.as_ref() && there(view);
        let places = self.all.iter().enumerate();
        let (at, view) = if back {
            places.rev().skip_while(|(i, _)| *i >= self.at).find(fits)?
        } else {
            places.skip(self.at.saturating_add(1)).find(fits)?
        };
        self.at = at;
        Some(view.clone())
    }

    pub(crate) fn threads(&self) -> Vec<&str> {
        let threads = self.all.iter().rev().filter_map(|view| match view {
            View::Thread(id) => Some(id.as_str()),
            _ => None,
        });
        threads.collect()
    }

    pub(crate) fn last_thread(&self, now: Option<&str>, there: impl Fn(&View) -> bool) -> Option<View> {
        let other = |view: &&View| matches!(view, View::Thread(id) if Some(id.as_str()) != now) && there(view);
        let (before, after) = self.all.split_at(self.at.min(self.all.len()));
        before.iter().rev().chain(after.iter().rev()).find(other).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: &str) -> View {
        View::Thread(id.into())
    }

    #[test]
    fn steps_go_back_and_forward_and_a_new_place_ends_the_way_ahead() {
        let mut trail = Trail::default();
        for id in ["a", "b", "gone", "c"] {
            trail.visit(&thread(id));
        }
        let there = |view: &View| *view != thread("gone");
        assert_eq!(trail.step(false, there), None);
        assert_eq!(trail.step(true, there), Some(thread("b")));
        trail.visit(&thread("b"));
        assert_eq!(trail.step(true, there), Some(thread("a")));
        assert_eq!(trail.step(true, there), None);
        assert_eq!(trail.step(false, there), Some(thread("b")));
        assert_eq!(trail.step(false, there), Some(thread("c")));
        trail.step(true, there);
        trail.visit(&View::Draft(None));
        assert_eq!(trail.step(false, there), None);
    }

    #[test]
    fn the_last_thread_takes_turns_between_two() {
        let mut trail = Trail::default();
        trail.visit(&thread("a"));
        trail.visit(&View::Page("issues".into()));
        trail.visit(&thread("b"));
        assert_eq!(trail.last_thread(Some("b"), |_| true), Some(thread("a")));
        assert_eq!(trail.threads(), ["b", "a"]);
        trail.visit(&thread("a"));
        assert_eq!(trail.last_thread(Some("a"), |_| true), Some(thread("b")));
        assert_eq!(trail.last_thread(None, |_| false), None);
    }
}
