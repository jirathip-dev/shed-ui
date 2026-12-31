use crate::model::{Status, Thread};
use crate::page::Action;
use crate::store::Store;

/// What it is called: in the settings, over its part of the list and as the label of its mark.
pub const NAME: &str = "Control thread";

/// What it is, for a place that shows none yet.
pub const ABOUT: &str = "One thread can keep an eye on the others for you. It hears when they fail, need you or are \
                         done, and may do no more than before.";

/// How to get one, after [`ABOUT`].
pub const CHOOSE: &str = "Choose “Make it the control thread” in the menu of a thread.";

const MAKE: &str = "Make it the control thread";
const OVER: &str = "Start over";
const END: &str = "End control thread";

impl Thread {
    /// Whether its menu offers to settle and to snooze it. The control thread stays.
    #[must_use]
    pub const fn can_be_put_away(&self) -> bool {
        !self.control && self.elsewhere.is_none()
    }

    /// What settles a thread of a linked computer from its row. None while it works, and when that is not allowed.
    #[must_use]
    pub fn settles_there(&self) -> Option<Action> {
        let place = self
            .elsewhere
            .as_ref()
            .filter(|e| e.may && !e.stays && e.asleep.is_none())?;
        let done = matches!(self.status, Status::Idle | Status::Failed);
        let (_, thread) = self.id.rsplit_once('/').filter(|_| done)?;
        let settle = Action::new("Settle", "far.settle").arg("computer", &place.computer);
        Some(settle.arg("thread", thread).arg("stay", "true"))
    }

    fn can_take_charge(&self) -> bool {
        self.parent.is_none() && self.moved.is_none() && !self.archived
    }
}

/// What makes a thread the control thread. It names the one that is in charge while that is asked, or none, since it counts only as long as that is so.
#[must_use]
pub fn take_over(thread: &str, from: &str) -> Action {
    Action::new(MAKE, "control.set").arg("thread", thread).arg("from", from)
}

/// What the menu of the control thread offers for that, from the top down. Each names the thread, since another one may take over while the person reads the question.
#[must_use]
pub fn in_charge(thread: &str) -> Vec<Action> {
    let over = "Start a new session? It keeps your orders, its note and what is open. The conversation stays to read.";
    vec![
        Action::new(OVER, "control.over").arg("thread", thread).confirm(over),
        Action::new(END, "control.off")
            .arg("thread", thread)
            .confirm("Make it a normal thread again?"),
    ]
}

impl Store {
    /// The control thread, when there is one.
    #[must_use]
    pub fn control(&self) -> Option<&Thread> {
        self.snapshot.threads.iter().find(|t| t.control)
    }

    /// What the menu of a thread offers about the control thread, from the top down. Nothing for one that cannot be it.
    #[must_use]
    pub fn control_menu(&self, thread: &str) -> Vec<Action> {
        let Some(thread) = self.thread(thread).filter(|t| t.can_take_charge()) else {
            return Vec::new();
        };
        if thread.control {
            return in_charge(&thread.id);
        }
        vec![match self.control() {
            Some(other) => take_over(&thread.id, &other.id).confirm(format!(
                "“{}” is the control thread now. Let this one take over?",
                other.title
            )),
            None => take_over(&thread.id, ""),
        }]
    }

    /// Whether text in the composer of a thread holds back the news of the control thread.
    #[must_use]
    pub fn holds_news(&self, thread: &str, text: &str) -> bool {
        !text.trim().is_empty() && self.control().is_some_and(|t| t.id == thread)
    }

    /// What to say where the control thread would be, while there is none.
    #[must_use]
    pub fn control_hint(&self) -> Option<String> {
        self.control().is_none().then(|| format!("{ABOUT} {CHOOSE}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Moved;
    use crate::{ListKind, ListOrder, Reach};

    fn store(control: bool) -> Store {
        let thread = |id: &str, control| Thread {
            id: id.into(),
            title: id.to_uppercase(),
            control,
            ..Thread::default()
        };
        let mut store = Store::default();
        store.snapshot.threads = vec![thread("a", false), thread("b", control)];
        store
    }

    fn offered(store: &Store, id: &str) -> Vec<(String, String, Option<String>)> {
        let menu = store.control_menu(id).into_iter();
        menu.map(|a| (a.name, a.act, a.confirm)).collect()
    }

    #[test]
    fn a_menu_offers_to_make_it_the_control_thread_and_that_one_to_start_over_or_end() {
        let make = "Make it the control thread".to_owned();
        assert_eq!(
            offered(&store(false), "a"),
            [(make.clone(), "control.set".into(), None)]
        );
        let store = store(true);
        let ask = Some("“B” is the control thread now. Let this one take over?".to_owned());
        assert_eq!(offered(&store, "a"), [(make, "control.set".into(), ask)]);
        let names: Vec<String> = offered(&store, "b").into_iter().map(|(name, ..)| name).collect();
        assert_eq!(names, ["Start over", "End control thread"]);
        assert!(offered(&store, "b").iter().all(|(.., confirm)| confirm.is_some()));
        for id in ["a", "b"] {
            let menu = store.control_menu(id);
            assert!(menu.iter().all(|a| a.args[0].value == id));
        }
        assert_eq!(store.control_menu("a")[0].args[1].value, "b");
        let away = |id: &str| store.thread(id).unwrap().can_be_put_away();
        assert_eq!(["a", "b"].map(away), [true, false]);
        let holds = |id: &str, text: &str| store.holds_news(id, text);
        assert_eq!(
            [holds("b", "Hi"), holds("b", " "), holds("a", "Hi")],
            [true, false, false]
        );
    }

    #[test]
    fn no_menu_offers_it_for_a_thread_that_cannot_be_it() {
        let cannot: [fn(&mut Thread); 3] = [
            |t| t.parent = Some("b".into()),
            |t| t.archived = true,
            |t| t.moved = Some(Moved::default()),
        ];
        for change in cannot {
            let mut store = store(false);
            change(&mut store.snapshot.threads[0]);
            assert_eq!(offered(&store, "a"), []);
        }
        assert_eq!(offered(&store(false), "nowhere"), []);
    }

    #[test]
    fn where_there_is_none_a_sentence_says_what_it_is_and_the_list_has_no_part_for_it() {
        let (with, without) = (store(true), store(false));
        assert_eq!(with.control_hint(), None);
        let hint = without.control_hint().unwrap();
        assert!(
            hint.starts_with("One thread can keep an eye") && hint.contains(MAKE),
            "{hint}"
        );
        for order in ListOrder::ALL {
            let first = |store: &Store| store.parts(&Reach::Here, "", None, order)[0].clone();
            assert_eq!(
                (first(&with).kind, first(&with).name.as_str()),
                (ListKind::Control, NAME)
            );
            assert_ne!(first(&without).kind, ListKind::Control);
        }
    }
}
