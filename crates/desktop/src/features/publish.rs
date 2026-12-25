use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, Window, actions, px};
use shed_ui_core::{PageCall, Reply};
use shed_ui_kit::{Icon, Kind, button};

use crate::base::feature::{Feature, Offer};
use crate::base::here::{Here, News};
use crate::base::part::{Asks, Part, Slot, on, open};

actions!(publish, [PublishIt]);

pub(crate) const FEATURE: Feature = Feature {
    offers: &[Offer::new::<PublishIt>("Publish repository", Icon::Up, 15).in_thread()],
    ..Feature::new(open::<Publish>)
};

/// Putting a project that is only on this computer on a site.
pub struct Publish {
    here: Entity<Here>,
}

impl Asks for Publish {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Publish {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Details)
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let here = self.here.read(cx);
        here.open.as_ref()?.thread.project.as_ref()?;
        here.git
            .as_ref()
            .filter(|g| g.repo && g.at.is_none() && g.remote.is_none())?;
        let publish = button("publish", "Publish repository", Kind::Outline, cx)
            .mt(px(4.))
            .on_click(cx.listener(|this, _, window, cx| this.begin(window, cx)));
        Some(publish.into_any_element())
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, PublishIt>(root, this, |this, window, cx| this.begin(window, cx))
    }
}

impl Publish {
    fn begin(&self, window: &Window, cx: &mut Context<Self>) {
        let open = self.here.read(cx).open.as_ref();
        let Some(project) = open.and_then(|o| o.thread.project.clone()) else {
            return self.notice("This thread has no project", true, cx);
        };
        let place = format!("project/{project}");
        self.ask(PageCall::Show { place }, window, cx, |this, reply, _, cx| {
            let Reply::Page { page } = reply else { return };
            match page.actions.into_iter().find(|a| a.act == "project.publish") {
                Some(form) => this.tell_all(News::Fill(form, None), cx),
                None => this.notice("This project has an origin already, or no repository", true, cx),
            }
        });
    }
}
