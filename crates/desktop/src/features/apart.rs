use gpui::{Context, Div, Entity, Window, actions};
use shed_ui_kit::Icon;

use crate::base::feature::{Feature, Key, Offer};
use crate::base::here::{Here, Wish};
use crate::base::part::{Asks, Part, Slot, on, open};

actions!(apart, [OwnWindow]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<OwnWindow>("own-window", "Thread in its own window, or back", "cmd-alt-o", 62).item(
            "View",
            42,
            "Thread in Its Own Window",
        ),
    ],
    offers: &[Offer::new::<OwnWindow>("Own window for this thread, or back", Icon::Window, 13).in_thread()],
    ..Feature::new(open::<Apart>)
};

/// Moving a thread to a window of its own and back.
pub struct Apart {
    here: Entity<Here>,
}

impl Asks for Apart {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Apart {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn fills(_: &Slot) -> bool {
        false
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, OwnWindow>(root, this, |this, _, cx| {
            if let Some(thread) = this.thread_id(cx) {
                this.wish(Wish::Apart(thread), cx);
            }
        })
    }
}
