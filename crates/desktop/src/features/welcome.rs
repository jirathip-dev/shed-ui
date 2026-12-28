use gpui::{Context, Div, Entity, Window, actions};
use serde::{Deserialize, Serialize};
use shed_ui_client::Link;
use shed_ui_core::Snapshot;
use shed_ui_kit::Icon;

use crate::base::feature::{Feature, Offer};
use crate::base::here::{Here, News, View};
use crate::base::part::{Asks, Part, on, open};

const ID: &str = "welcome";

actions!(welcome, [OpenWelcome]);

pub(crate) const FEATURE: Feature = Feature {
    offers: &[Offer::new::<OpenWelcome>("Welcome", Icon::Mark, 40)],
    ..Feature::new(open::<Welcome>)
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    seen: bool,
}

/// Opens the first steps once, where nothing was done yet.
pub struct Welcome {
    here: Entity<Here>,
}

impl Asks for Welcome {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

fn untouched(snap: &Snapshot) -> bool {
    !snap.host.is_empty() && snap.projects.is_empty() && snap.threads.is_empty()
}

impl Part for Welcome {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn actions(part: &Entity<Self>, root: Div) -> Div {
        on::<_, OpenWelcome>(root, part, |this, _, cx| this.go(ID, cx))
    }

    fn hear(&mut self, news: &News, _: &mut Window, cx: &mut Context<Self>) {
        if !matches!(news, News::Synced(_)) {
            return;
        }
        let here = self.here.read(cx);
        if here.link != Link::Online || here.snap.host.is_empty() || here.prefs.own::<Own>(ID).seen {
            return;
        }
        let first = untouched(&here.snap) && here.alone.is_none() && matches!(here.view(), View::Home | View::Draft(_));
        self.remember(ID, &Own { seen: true }, cx);
        if first {
            self.go(ID, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_service_with_nothing_in_it_is_new() {
        let mut snap = Snapshot::default();
        assert!(!untouched(&snap));
        snap.host = "Mac".into();
        assert!(untouched(&snap));
        snap.projects.push(shed_ui_core::Project::default());
        assert!(!untouched(&snap));
    }
}
