use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, FontWeight, Window, div, px};
use serde::{Deserialize, Serialize};
use shed_ui_client::Link;
use shed_ui_core::warning::{self, Second, Shown};
use shed_ui_kit::{Icon, ROUND, Relief, Theme, icon};

use crate::base::feature::Feature;
use crate::base::here::{Here, News};
use crate::base::part::{Asks, Part, Slot, open};

pub(crate) const FEATURE: Feature = Feature::new(open::<Warnings>);

const ID: &str = "warnings";
const WIDE: f32 = 440.;
const SECOND: Duration = Duration::from_secs(1);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    seen: String,
}

/// Says once, at the top of the middle column, what went wrong beside the threads.
pub struct Warnings {
    here: Entity<Here>,
    shown: Option<Shown>,
    counts: bool,
}

impl Asks for Warnings {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Warnings {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            here,
            shown: None,
            counts: false,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Warning)
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(Self::bar(self.shown.as_ref()?, cx).into_any_element())
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(news, News::Synced(_)) || self.here.read(cx).alone.is_some() {
            return;
        }
        let here = self.here.read(cx);
        let online = here.link == Link::Online;
        let still = self.shown.take().filter(|_| online);
        self.shown = still.and_then(|shown| shown.still(&here.snap.warnings));
        if online {
            self.next(cx);
        }
        self.count(window, cx);
        cx.notify();
    }
}

impl Warnings {
    fn next(&mut self, cx: &Context<Self>) {
        if self.shown.is_none() {
            let here = self.here.read(cx);
            let seen = here.prefs.own::<Own>(ID).seen;
            let fresh = warning::fresh(&seen, &here.snap.warnings);
            self.shown = fresh.into_iter().next().map(Shown::new);
        }
    }

    fn count(&mut self, window: &Window, cx: &Context<Self>) {
        if self.shown.is_none() || std::mem::replace(&mut self.counts, true) {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(SECOND).await;
                if !this.update_in(cx, Self::pass).unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn pass(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let clear = window.is_window_active() && !self.here.read(cx).covered;
        match self.shown.as_mut().map(|shown| shown.second(clear)) {
            Some(Second::Seen) => self.know(cx),
            Some(Second::Over) => {
                self.shown = None;
                self.next(cx);
                cx.notify();
            }
            Some(Second::Stays) | None => {}
        }
        self.counts = self.shown.is_some();
        self.counts
    }

    fn know(&self, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let here = self.here.read(cx);
        let seen = here.prefs.own::<Own>(ID).seen;
        let seen = warning::remember(&seen, std::slice::from_ref(&shown.warning), &here.snap.warnings);
        self.remember(ID, &Own { seen }, cx);
    }

    fn enter(&mut self, cx: &mut Context<Self>) {
        self.know(cx);
        if let Some(shown) = self.shown.take() {
            self.go(shown.warning.place, cx);
        }
        self.next(cx);
        cx.notify();
    }

    fn bar(shown: &Shown, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let warning = &shown.warning;
        let words = div()
            .flex_1()
            .min_w_0()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(warning.text.clone()))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(t.muted)
                    .line_clamp(3)
                    .child(warning.about.clone()),
            );
        let bar = div()
            .id("warning")
            .role(gpui::accesskit::Role::Alert)
            .aria_label(format!("{}. {}", warning.text, warning.about))
            .tab_index(0)
            .occlude()
            .flex()
            .items_center()
            .gap(px(12.))
            .w_full()
            .max_w(px(WIDE))
            .px(px(15.))
            .py(px(11.))
            .rounded(px(ROUND))
            .raised(cx)
            .cursor_pointer()
            .focus_visible(move |s| s.border_color(t.primary))
            .child(icon(Icon::Alert, 17., t.need))
            .child(words)
            .child(icon(Icon::Right, 13., t.faint))
            .on_click(cx.listener(|this, _, _, cx| this.enter(cx)));
        div()
            .absolute()
            .top(px(46.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .px(px(16.))
            .child(bar)
    }
}
