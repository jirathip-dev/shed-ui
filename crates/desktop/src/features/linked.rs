use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, Stateful, Window, actions, div, px};
use shed_ui_core::{GitCall, Linked as Item, Thread, Tie};
use shed_ui_kit::{Icon, Theme, icon, icon_button, rule, tag};

use crate::base::feature::{Feature, Offer};
use crate::base::here::Here;
use crate::base::look::pull_color;
use crate::base::naming::{Naming, Words};
use crate::base::part::{Asks, Part, Slot, on, open};

actions!(linked, [LinkItem]);

const WORDS: Words = Words {
    title: "Link to this thread",
    hint: "#12, ENG-4 or a web address",
    ok: "Link",
};

pub(crate) const FEATURE: Feature = Feature {
    offers: &[Offer::new::<LinkItem>("Link a pull request or issue", Icon::Issue, 14).in_thread()],
    ..Feature::new(open::<Linked>)
};

/// The pull requests, issues and pages that belong to a thread's work.
pub struct Linked {
    here: Entity<Here>,
}

impl Asks for Linked {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Linked {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Details)
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.here.read(cx).open.as_ref()?.thread.clone();
        let rows = thread.linked.iter().enumerate();
        let rows: Vec<_> = rows.map(|(i, item)| Self::row(i, item, &thread, cx)).collect();
        let more = Self::line("link-more", cx)
            .text_color(Theme::of(cx).muted)
            .child(icon(Icon::Plus, 14., Theme::of(cx).faint))
            .child("Link a pull request or issue")
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let all = div()
            .flex()
            .flex_col()
            .child(div().py(px(4.)).child(rule(cx)))
            .children(rows)
            .child(more);
        Some(all.into_any_element())
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, LinkItem>(root, this, |this, window, cx| this.add(window, cx))
    }
}

impl Linked {
    fn line(id: impl Into<gpui::ElementId>, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        div()
            .id(id)
            .role(gpui::accesskit::Role::Button)
            .group("linked")
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(28.))
            .px(px(6.))
            .mx(px(-6.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
    }

    fn row(index: usize, item: &Item, thread: &Thread, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let word = item.state.clone().unwrap_or_default();
        let glyph = match item.kind {
            Tie::Pull => Icon::Pull,
            Tie::Issue => Icon::Issue,
            Tie::Site => Icon::Globe,
        };
        let (id, gone) = (thread.id.clone(), item.link.clone());
        let remove = icon_button(("unlink", index), Icon::Close, "Remove this link", cx)
            .size(px(20.))
            .invisible()
            .group_hover("linked", gpui::Styled::visible)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                let (thread, link) = (id.clone(), gone.clone());
                this.tell(GitCall::Unlink { thread, link }, window, cx);
            }));
        let (place, link) = (item.place.clone(), item.link.clone());
        Self::line(("linked", index), cx)
            .child(icon(glyph, 14., pull_color(&word, &t)))
            .child(div().flex_1().min_w_0().truncate().child(item.called()))
            .child(remove)
            .when(!word.is_empty(), |s| s.child(tag(word.clone(), pull_color(&word, &t))))
            .on_click(cx.listener(move |this, _, _, cx| match &place {
                Some(place) => this.go(place.clone(), cx),
                None if link.starts_with("https://") || link.starts_with("http://") => cx.open_url(&link),
                None => {}
            }))
    }

    fn add(&self, window: &Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread_id(cx) else { return };
        let call = move |item| {
            let thread = thread.clone();
            GitCall::Link { thread, item }.into()
        };
        Naming::cover(&self.here, WORDS, "", call, window, cx);
    }
}
