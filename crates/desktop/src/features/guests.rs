use gpui::{Context, Div, Entity, Window, actions};
use shed_ui_kit::Icon;

use crate::base::feature::{Feature, Offer};
use crate::base::here::{Here, View};
use crate::base::part::{Asks, Part, on, open};

actions!(guests, [ShareThread]);

pub(crate) const FEATURE: Feature = Feature {
    offers: &[Offer::new::<ShareThread>("Share with a guest", Icon::Person, 42).in_thread()],
    ..Feature::new(open::<Guests>)
};

/// Opens the page on which the open thread is shared.
pub struct Guests {
    here: Entity<Here>,
}

impl Asks for Guests {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Guests {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn actions(part: &Entity<Self>, root: Div) -> Div {
        on::<_, ShareThread>(root, part, |this, _, cx| {
            let View::Thread(thread) = this.here.read(cx).view.clone() else {
                return;
            };
            this.go(format!("guest/{thread}"), cx);
        })
    }
}
