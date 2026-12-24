use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, Window, actions, px};
use shed_ui_core::{Reply, ThreadCall};
use shed_ui_kit::{Icon, icon_button};

use crate::base::feature::{Feature, Offer, Slash};
use crate::base::here::{Here, News, View};
use crate::base::part::{Asks, Part, Slot, on, open};

const FORK: &str = "fork";
const CLEAR: &str = "clear";

actions!(fork, [ForkThread, ClearThread, RestartAgent]);

pub(crate) const FEATURE: Feature = Feature {
    offers: &[
        Offer::new::<ForkThread>("Fork this thread", Icon::Branch, 9).in_thread(),
        Offer::new::<ClearThread>("Start a new session in this thread", Icon::Spark, 10).in_thread(),
        Offer::new::<RestartAgent>("Restart the agent", Icon::Refresh, 11).in_thread(),
    ],
    slashes: &[
        Slash {
            name: FORK,
            about: "Go on from the last reply in a new thread",
        },
        Slash {
            name: CLEAR,
            about: "Start a new session here. The agent forgets what is above",
        },
    ],
    ..Feature::new(open::<Fork>)
};

/// Going on from a thread elsewhere, or in it with a new agent.
pub struct Fork {
    here: Entity<Here>,
}

impl Asks for Fork {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Fork {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Message(..))
    }

    fn slot(&mut self, slot: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let &Slot::Message(item, _) = slot else { return None };
        let button = icon_button(("fork", item), Icon::Branch, "Fork from this response", cx)
            .size(px(24.))
            .on_click(cx.listener(move |this, _, window, cx| this.fork(Some(item), window, cx)));
        Some(button.into_any_element())
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Slash(FORK, _) => self.fork(None, window, cx),
            News::Slash(CLEAR, _) => self.clear(window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, ForkThread>(root, this, |this, window, cx| this.fork(None, window, cx));
        let root = on::<_, ClearThread>(root, this, |this, window, cx| this.clear(window, cx));
        on::<_, RestartAgent>(root, this, |this, window, cx| this.restart(window, cx))
    }
}

impl Fork {
    fn fork(&self, item: Option<u64>, window: &Window, cx: &Context<Self>) {
        let Some(thread) = self.thread_id(cx) else { return };
        self.ask(ThreadCall::Fork { thread, item }, window, cx, |this, reply, _, cx| {
            if let Reply::Thread { thread } = reply {
                this.show(View::Thread(thread.id), cx);
            }
        });
    }

    fn clear(&self, window: &Window, cx: &Context<Self>) {
        let Some(thread) = self.thread_id(cx) else { return };
        self.tell(ThreadCall::Clear { thread }, window, cx);
    }

    fn restart(&self, window: &Window, cx: &Context<Self>) {
        let Some(thread) = self.thread_id(cx) else { return };
        self.ask(ThreadCall::Restart { thread }, window, cx, |this, _, _, cx| {
            this.notice("The agent starts again with your next message", false, cx);
        });
    }
}
