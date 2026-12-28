use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, Window, div, px};
use shed_ui_core::{Limit, LimitCall, Thread, ThreadCall, fmt};
use shed_ui_kit::{Icon, Kind, Theme, alpha, button, icon};

use crate::base::feature::Feature;
use crate::base::here::Here;
use crate::base::part::{Asks, Part, Slot, open};
use crate::base::text::now;

pub(crate) const FEATURE: Feature = Feature::new(open::<Limits>);

/// What to do about a thread that reached its agent's usage limit.
pub struct Limits {
    here: Entity<Here>,
}

fn told(limit: &Limit) -> String {
    let left = |at: u64| fmt::duration(at.saturating_sub(now()));
    match (limit.resume, limit.resets) {
        (Some(at), _) => format!("Goes on by itself in {}", left(at)),
        (None, Some(at)) if at > now() => format!("Resets in {}", left(at)),
        (None, Some(_)) => "The limit has reset".into(),
        (None, None) => "The agent did not say when it resets".into(),
    }
}

impl Asks for Limits {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Limits {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::AbovePrompt)
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.here.read(cx).open.as_ref()?.thread.clone();
        let limit = thread.limit.clone()?;
        Some(Self::banner(&thread, &limit, cx))
    }
}

impl Limits {
    fn banner(thread: &Thread, limit: &Limit, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let id = thread.id.clone();
        let act = |name: &'static str, kind: Kind, call: LimitCall| {
            button(name, name, kind, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.tell(call.clone(), window, cx)))
        };
        let at_reset = |resume: bool| LimitCall::AtReset {
            thread: id.clone(),
            resume,
        };
        let ahead = limit.resets.filter(|at| *at > now());
        let later = ahead.filter(|_| limit.resume.is_none());
        let away = ahead
            .filter(|_| thread.snoozed.is_none() && thread.can_be_put_away())
            .map(|at| {
                let (thread, until) = (thread.id.clone(), Some(at));
                button("snooze-limit", "Snooze until reset", Kind::Ghost, cx).on_click(cx.listener(
                    move |this, _, window, cx| {
                        let thread = thread.clone();
                        this.tell(ThreadCall::Snooze { thread, until }, window, cx);
                    },
                ))
            });
        let go_on = LimitCall::Resume { thread: id.clone() };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .pl(px(12.))
            .pr(px(6.))
            .py(px(5.))
            .rounded(px(10.))
            .bg(alpha(t.fg, 0.05))
            .child(icon(Icon::Clock, 15., t.muted))
            .child(div().child("Usage limit reached"))
            .child(div().flex_1().text_color(t.muted).child(told(limit)))
            .children(away)
            .children(later.map(|_| act("Resume at reset", Kind::Ghost, at_reset(true))))
            .children(limit.resume.map(|_| act("Cancel", Kind::Ghost, at_reset(false))))
            .child(act("Resume now", Kind::Outline, go_on))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_says_what_comes_next() {
        let limit = |resets, resume| Limit {
            since: 0,
            resets,
            resume,
        };
        let later = now() + 7_230;
        assert!(told(&limit(Some(later), None)).starts_with("Resets in 2h"));
        assert!(told(&limit(Some(later), Some(later))).starts_with("Goes on by itself in 2h"));
        assert_eq!(told(&limit(Some(5), None)), "The limit has reset");
        assert_eq!(told(&limit(None, None)), "The agent did not say when it resets");
    }
}
