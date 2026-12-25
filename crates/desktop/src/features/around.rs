use gpui::{Context, Div, Entity, Window, actions};
use shed_ui_core::{PageCall, Reply};

use crate::base::feature::{Feature, Key};
use crate::base::here::{Here, News, View};
use crate::base::part::{Asks, Part, on, open};

actions!(around, [Back, Forward, LastThread]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<Back>("back", "Back", "cmd-[", 63).item("View", 43, "Back"),
        Key::new::<Forward>("forward", "Forward", "cmd-]", 64).item("View", 44, "Forward"),
        Key::new::<LastThread>("last-thread", "The thread before this one", "ctrl-tab", 65).item(
            "View",
            45,
            "Last Thread",
        ),
    ],
    ..Feature::new(open::<Around>)
};

/// Going back and forward, and following links to pull requests and issues.
pub struct Around {
    here: Entity<Here>,
}

impl Asks for Around {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Around {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        if let News::Follow(link) = news {
            self.follow(link.clone(), window, cx);
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, Back>(root, this, |this, _, cx| this.step(true, cx));
        let root = on::<_, Forward>(root, this, |this, _, cx| this.step(false, cx));
        on::<_, LastThread>(root, this, |this, _, cx| {
            if let Some(view) = this.here.read(cx).last_thread() {
                this.show(view, cx);
            }
        })
    }
}

impl Around {
    fn step(&self, back: bool, cx: &mut Context<Self>) {
        if let Some(view) = self.here.update(cx, |here, _| here.step(back)) {
            self.show(view, cx);
        }
    }

    fn follow(&self, link: String, window: &Window, cx: &Context<Self>) {
        let outside = link.clone();
        self.ask_or(
            PageCall::Find { link: link.clone() },
            window,
            cx,
            move |this, reply, _, cx| match reply {
                Reply::Outcome { outcome } if outcome.place.is_some() => {
                    this.show(View::Page(outcome.place.unwrap_or_default()), cx);
                }
                _ => cx.open_url(&link),
            },
            move |_, _, _, cx| cx.open_url(&outside),
        );
    }
}
