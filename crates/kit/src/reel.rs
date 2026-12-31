use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use gpui::{AnyElement, App, List, ListAlignment, ListOffset, ListState, Pixels, Point, Window, list, px};

const AHEAD: f32 = 160.;
const LEAD: usize = 2;

/// A long list of which only the rows in sight are built. It stays where the person looks when others come or go.
pub struct Reel {
    state: ListState,
    guess: Pixels,
    keys: Vec<String>,
    sight: BTreeSet<String>,
}

fn changed(old: &[String], new: &[String]) -> Option<(Range<usize>, usize)> {
    let same = |(a, b): &(&String, &String)| a == b;
    let head = old.iter().zip(new).take_while(same).count();
    let room = old.len().min(new.len()) - head;
    let tail = old.iter().rev().zip(new.iter().rev()).take(room);
    let tail = tail.take_while(same).count();
    let (range, count) = (head..old.len() - tail, new.len() - tail - head);
    (!range.is_empty() || count > 0).then_some((range, count))
}

impl Reel {
    /// A list whose rows are about this high, which counts for those that were never in sight.
    #[must_use]
    pub fn new(guess: Pixels) -> Self {
        Self {
            state: ListState::new(0, ListAlignment::Top, px(AHEAD)),
            guess,
            keys: Vec::new(),
            sight: BTreeSet::new(),
        }
    }

    #[must_use]
    pub fn keys(&self) -> &[String] {
        &self.keys
    }

    /// Take these rows. At its very top the list stays there, else the first row in sight keeps its place.
    pub fn set(&mut self, keys: Vec<String>) {
        let Some((range, count)) = changed(&self.keys, &keys) else {
            return;
        };
        let view = self.state.viewport_bounds();
        let whole = |(i, _): &(usize, &String)| {
            let row = self.state.bounds_for_item(*i);
            row.is_some_and(|row| row.top() >= view.top() && row.bottom() <= view.bottom())
        };
        let sight: BTreeSet<String> = self
            .keys
            .iter()
            .enumerate()
            .filter(whole)
            .map(|(_, key)| key.clone())
            .collect();
        if !sight.is_empty() {
            self.sight = sight;
        }
        let top = self.state.logical_scroll_top();
        let offset_in_item = top.offset_in_item;
        let at_top = top.item_ix == 0 && offset_in_item <= px(0.);
        self.state.splice(range, count);
        drop(self.state.clone().with_uniform_item_height(self.guess));
        let places: HashMap<&str, usize> = keys.iter().enumerate().map(|(i, k)| (k.as_str(), i)).collect();
        let seen = self.keys.get(top.item_ix..).unwrap_or_default();
        let kept = seen
            .iter()
            .enumerate()
            .find_map(|(i, key)| Some((i, *places.get(key.as_str())?)));
        let to = match kept {
            _ if at_top => ListOffset::default(),
            Some((0, item_ix)) => ListOffset {
                item_ix,
                offset_in_item,
            },
            Some((_, item_ix)) => ListOffset {
                item_ix,
                offset_in_item: px(0.),
            },
            None => ListOffset {
                item_ix: keys.len().saturating_sub(1),
                offset_in_item: px(0.),
            },
        };
        self.state.scroll_to(to);
        self.keys = keys;
    }

    /// Where a row ends in the window, when it is in sight.
    #[must_use]
    pub fn end(&self, key: &str) -> Option<Pixels> {
        let at = self.keys.iter().position(|k| k == key)?;
        self.state.bounds_for_item(at).map(|b| b.bottom())
    }

    /// The middle of each row that is in sight, in the window.
    pub fn middles(&self) -> impl Iterator<Item = (&str, Point<Pixels>)> {
        let place = |(i, key)| Some((String::as_str(key), self.state.bounds_for_item(i)?.center()));
        self.keys.iter().enumerate().filter_map(place)
    }

    /// Bring a row into sight. One that is there already does not move.
    pub fn reveal(&self, key: &str) {
        let Some(at) = self.keys.iter().position(|k| k == key) else {
            return;
        };
        let first = self.state.logical_scroll_top().item_ix;
        let stood = |at: usize| self.keys.get(at).is_some_and(|key| self.sight.contains(key));
        let between = || at.checked_sub(1).is_some_and(stood) && stood(at + 1);
        if self.state.bounds_for_item(first).is_none() && (stood(at) || between()) {
            return;
        }
        if self.state.bounds_for_item(at).is_some() {
            self.state.scroll_to_reveal_item(at);
        } else {
            self.state.scroll_to(ListOffset {
                item_ix: at.saturating_sub(LEAD),
                offset_in_item: px(0.),
            });
        }
    }

    /// The list. `row` builds the row at a place, and is only asked for those in sight and a few around them.
    pub fn draw(&self, row: impl FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static) -> List {
        list(self.state.clone(), row)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::prelude::*;
    use gpui::{Context, Entity, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, div, point, size};

    use super::*;

    const HIGH: f32 = 50.;
    const WINDOW: f32 = 800.;
    const MOST: usize = 24;

    struct Shown {
        reel: Reel,
        built: Rc<RefCell<Vec<String>>>,
    }

    impl Render for Shown {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (keys, built) = (self.reel.keys().to_vec(), Rc::clone(&self.built));
            let rows = self.reel.draw(move |at, _, _| {
                let key = keys[at].clone();
                built.borrow_mut().push(key.clone());
                let row = div().h(px(HIGH)).w_full();
                row.debug_selector(move || key).into_any_element()
            });
            div().size_full().child(rows.size_full())
        }
    }

    fn names(count: usize) -> Vec<String> {
        (0..count).map(|n| format!("t{n}")).collect()
    }

    fn shown(cx: &mut TestAppContext, count: usize) -> (Entity<Shown>, &mut VisualTestContext) {
        let (view, cx) = cx.add_window_view(|_, _| Shown {
            reel: Reel::new(px(HIGH)),
            built: Rc::default(),
        });
        cx.simulate_resize(size(px(264.), px(WINDOW)));
        give(&view, cx, names(count));
        (view, cx)
    }

    fn give(view: &Entity<Shown>, cx: &mut VisualTestContext, keys: Vec<String>) -> usize {
        view.update(cx, |view, cx| {
            view.reel.set(keys);
            view.built.borrow_mut().clear();
            cx.notify();
        });
        cx.run_until_parked();
        view.read_with(cx, |view, _| view.built.borrow().len())
    }

    fn scroll(view: &Entity<Shown>, cx: &mut VisualTestContext, by: f32) -> usize {
        view.update(cx, |view, _| view.built.borrow_mut().clear());
        cx.simulate_event(ScrollEvent {
            position: point(px(100.), px(100.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        view.read_with(cx, |view, _| view.built.borrow().len())
    }

    fn top(cx: &mut VisualTestContext, key: &'static str) -> Option<f32> {
        cx.debug_bounds(key).map(|b| f32::from(b.top()))
    }

    #[gpui::test]
    fn of_500_threads_only_those_in_sight_are_built(cx: &mut TestAppContext) {
        let (view, cx) = shown(cx, 500);
        let mut keys = names(500);
        let built = give(&view, cx, keys.clone());
        assert!((16..=MOST).contains(&built), "{built} rows for one event");
        keys.swap(3, 400);
        let built = give(&view, cx, keys);
        assert!(built <= 2 * MOST, "{built} rows when two change places");
        for _ in 0..5 {
            let built = scroll(&view, cx, 900.);
            assert!(built <= 2 * MOST, "{built} rows for a scroll");
        }
        assert!(view.read_with(cx, |view, _| view.reel.state.logical_scroll_top().item_ix) >= 80);
    }

    #[gpui::test]
    fn the_first_row_in_sight_stays_when_others_come_go_or_move(cx: &mut TestAppContext) {
        let (view, cx) = shown(cx, 100);
        scroll(&view, cx, 1_010.);
        assert_eq!(top(cx, "t20"), Some(-10.));
        let mut keys = names(100);
        keys.insert(0, "new".into());
        let last = keys.remove(90);
        keys.insert(1, last);
        give(&view, cx, keys.clone());
        assert_eq!(top(cx, "t20"), Some(-10.));
        keys.retain(|k| k != "t20");
        give(&view, cx, keys);
        assert_eq!(top(cx, "t21"), Some(0.));
    }

    #[gpui::test]
    fn at_its_top_the_list_shows_what_comes_first(cx: &mut TestAppContext) {
        let (view, cx) = shown(cx, 60);
        let mut keys = names(60);
        keys.insert(0, "new".into());
        give(&view, cx, keys);
        assert_eq!(top(cx, "new"), Some(0.));
    }

    #[gpui::test]
    fn the_free_place_begins_where_the_last_row_ends(cx: &mut TestAppContext) {
        let (view, cx) = shown(cx, 4);
        assert_eq!(view.read_with(cx, |view, _| view.reel.end("t3")), Some(px(4. * HIGH)));
        give(&view, cx, names(200));
        assert_eq!(view.read_with(cx, |view, _| view.reel.end("t199")), None);
        give(&view, cx, Vec::new());
        assert_eq!(view.read_with(cx, |view, _| view.reel.end("t3")), None);
    }

    #[gpui::test]
    fn a_row_far_away_is_brought_into_sight(cx: &mut TestAppContext) {
        let (view, cx) = shown(cx, 500);
        for key in ["t300", "t301", "t2"] {
            view.update(cx, |view, cx| {
                view.reel.reveal(key);
                cx.notify();
            });
            cx.run_until_parked();
            let at = top(cx, key).unwrap();
            assert!((0. ..=WINDOW - HIGH).contains(&at), "{key} at {at}");
        }
    }

    #[gpui::test]
    fn a_row_in_sight_does_not_move_when_it_is_revealed_also_a_new_one(cx: &mut TestAppContext) {
        let (view, cx) = shown(cx, 100);
        scroll(&view, cx, 1_010.);
        let mut keys = names(100);
        keys.insert(25, "new".into());
        for key in ["t22", "t30", "new"] {
            view.update(cx, |view, cx| {
                if key == "new" {
                    view.reel.set(keys.clone());
                }
                view.reel.reveal(key);
                cx.notify();
            });
            cx.run_until_parked();
            assert_eq!(top(cx, "t21"), Some(40.), "{key}");
        }
        assert_eq!(top(cx, "new"), Some(240.));
        view.update(cx, |view, cx| {
            view.reel.reveal("t3");
            cx.notify();
        });
        cx.run_until_parked();
        assert!(top(cx, "t3").is_some_and(|at| (0. ..WINDOW).contains(&at)));
    }

    #[test]
    fn only_what_differs_between_two_lists_is_replaced() {
        let of = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(changed(&of("a b c"), &of("a b c")), None);
        assert_eq!(changed(&of("a b c"), &of("a x b c")), Some((1..1, 1)));
        assert_eq!(changed(&of("a b c d"), &of("a c b d")), Some((1..3, 2)));
        assert_eq!(changed(&of("a a"), &of("a")), Some((1..2, 0)));
    }
}
