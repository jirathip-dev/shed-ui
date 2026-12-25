use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, Window, actions, div, px};
use shed_ui_core::Moved;
use shed_ui_kit::{Icon, Kind, Theme, alpha, button, icon};

use crate::base::feature::{Feature, Offer};
use crate::base::here::{Here, View};
use crate::base::part::{Asks, Part, Slot, on, open};

actions!(far, [MoveThread]);

pub(crate) const FEATURE: Feature = Feature {
    offers: &[Offer::new::<MoveThread>("Continue on another computer", Icon::Machine, 43).in_thread()],
    ..Feature::new(open::<Far>)
};

/// Moves the open thread to another computer, and says where one went.
pub struct Far {
    here: Entity<Here>,
}

impl Asks for Far {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Far {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn actions(part: &Entity<Self>, root: Div) -> Div {
        on::<_, MoveThread>(root, part, |this, _, cx| {
            let View::Thread(thread) = this.here.read(cx).view.clone() else {
                return;
            };
            this.go(format!("move/{thread}"), cx);
        })
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::AbovePrompt)
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = &self.here.read(cx).open.as_ref()?.thread;
        let (id, moved) = (thread.id.clone(), thread.moved.clone()?);
        Some(Self::banner(&id, &moved, cx))
    }
}

impl Far {
    fn banner(id: &str, moved: &Moved, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let to = |key: &'static str, name: &'static str, kind: Kind, place: String| {
            button(key, name, kind, cx).on_click(cx.listener(move |this, _, _, cx| this.go(place.clone(), cx)))
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .pl(px(12.))
            .pr(px(6.))
            .py(px(6.))
            .rounded(px(10.))
            .bg(alpha(t.primary, 0.09))
            .child(icon(Icon::Machine, 15., t.primary))
            .child(div().flex_1().child(format!("This thread goes on on {}", moved.name)))
            .child(to("move-more", "More", Kind::Ghost, format!("move/{id}")))
            .child(to("move-open", "Open it there", Kind::Outline, moved.place.clone()))
            .into_any_element()
    }
}
