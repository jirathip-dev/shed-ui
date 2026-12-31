use std::any::Any;
use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{Context, Div, Entity, ExternalPaths, Stateful, Window, div, px};
use shed_ui_core::{ListKind, ListPart, ShelfCall, Thread, ThreadCall};
use shed_ui_kit::{Icon, Relief, Theme, alpha, icon, over_group};

use super::Sidebar;
use super::lines::{placeable, shown, still_here, takes, wakes};
use crate::base::carried::Carried;
use crate::base::here::{News, View, Wish};
use crate::base::part::Asks;

const EDGE: f32 = 11.;
const ONTO: &str = "onto";

type To = (bool, Option<String>, Option<String>);

pub(super) fn ids(threads: &[Thread]) -> Vec<String> {
    threads.iter().map(|t| t.id.clone()).collect()
}

const fn ordered(kind: ListKind) -> bool {
    !matches!(
        kind,
        ListKind::Control | ListKind::NeedsYou | ListKind::Newest | ListKind::Snoozed | ListKind::Settled
    )
}

fn fits(what: &dyn Any, threads: bool, whole: bool) -> bool {
    let carried = what.downcast_ref::<Carried>();
    let fits = |carried: &Carried| if carried.group.is_some() { whole } else { threads };
    carried.is_none_or(|carried| fits(carried) && !placeable(&carried.threads).is_empty())
}

fn above_group(what: &dyn Any, at: Option<&String>) -> bool {
    let other = |own: &String| at.is_some_and(|at| at != own);
    fits(what, true, true)
        && what
            .downcast_ref::<Carried>()
            .and_then(|carried| carried.group.as_ref())
            .is_none_or(other)
}

fn dragged(base: Stateful<Div>, carried: Carried, this: &Entity<Sidebar>) -> Stateful<Div> {
    let this = this.downgrade();
    base.on_drag(carried, move |carried, _, _, cx| {
        let held = cx.new(|_| carried.clone());
        this.update(cx, |this, cx| {
            this.unpoint(cx);
            this.carrying = Some(held.downgrade());
            cx.notify();
        })
        .ok();
        held
    })
}

impl Sidebar {
    pub(super) fn put(&mut self, threads: &[Thread], to: To, window: &Window, cx: &Context<Self>) {
        let (pinned, group, above) = to;
        if above.as_ref().is_some_and(|id| threads.iter().any(|t| t.id == *id)) {
            return;
        }
        let threads = &placeable(threads)[..];
        if threads.is_empty() {
            return;
        }
        let call = ShelfCall::Put {
            threads: ids(threads),
            pinned,
            group,
            above,
        };
        self.shelve(threads, "", vec![call.into()], window, cx);
        self.wake(threads, window, cx);
    }

    fn wake(&self, threads: &[Thread], window: &Window, cx: &Context<Self>) {
        for call in wakes(threads) {
            self.tell(call, window, cx);
        }
    }

    fn order_group(&mut self, carried: &Carried, above: Option<String>, window: &Window, cx: &Context<Self>) {
        if let Some(group) = carried.group.clone().filter(|own| above.as_ref() != Some(own)) {
            let whole = self.members(&group, cx);
            let call = ShelfCall::Arrange { group, above };
            self.shelve(&whole, "", vec![call.into()], window, cx);
        }
    }

    pub(super) fn settle(&mut self, threads: &[Thread], window: &Window, cx: &Context<Self>) {
        let settle = |thread| ThreadCall::Settle { thread, settled: true }.into();
        let threads = &still_here(threads)[..];
        let calls = ids(threads).into_iter().map(settle).collect();
        self.shelve(threads, "Settled", calls, window, cx);
    }

    fn drop_on(&mut self, carried: &Carried, at: &Thread, window: &mut Window, cx: &mut Context<Self>) {
        if carried.threads.iter().any(|t| t.id == at.id) {
            return;
        }
        if carried.group.is_some() {
            self.order_group(carried, at.group.clone(), window, cx);
        } else if at.group.is_some() {
            self.picked.clear();
            self.join(&carried.threads, at.group.clone(), window, cx);
            self.wake(&carried.threads, window, cx);
        } else {
            self.picked.clear();
            self.wake(&carried.threads, window, cx);
            let both: Vec<Thread> = carried.threads.iter().chain([at]).cloned().collect();
            self.new_group(&both, window, cx);
        }
    }

    pub(super) fn row_drag(
        &self,
        base: Stateful<Div>,
        kind: ListKind,
        thread: &Thread,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let carried = Carried {
            threads: self.chosen(thread),
            group: None,
        };
        let id = thread.id.clone();
        let base =
            dragged(base, carried, &cx.entity()).on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                let paths: Vec<PathBuf> = paths.paths().to_vec();
                this.wish(Wish::Into(View::Thread(id.clone()), News::Attach(paths)), cx);
            }));
        if matches!(kind, ListKind::Control | ListKind::Snoozed | ListKind::Settled) {
            return base;
        }
        let t = Theme::of(cx);
        let line = ordered(kind);
        let at = thread.clone();
        let top = if line { EDGE } else { 0. };
        let (group, own) = (thread.group.clone(), thread.group.clone());
        let ring = div()
            .can_drop(move |what, _, _| above_group(what, own.as_ref()))
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .top(px(-top))
            .rounded(px(11.))
            .border_1()
            .border_color(gpui::transparent_black());
        let ring = over_group::<Carried>(ring, ONTO, move |s| s.bg(alpha(t.info, 0.16)).border_color(t.info));
        let onto = div()
            .can_drop(move |what, _, _| above_group(what, group.as_ref()))
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .top(px(top))
            .group(ONTO)
            .child(ring)
            .on_drop(cx.listener(move |this, carried: &Carried, window, cx| this.drop_on(carried, &at, window, cx)));
        base.child(onto).when(line, |s| s.child(Self::edge(thread, cx)))
    }

    fn edge(thread: &Thread, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let at = thread.clone();
        let group = thread.group.clone();
        div()
            .can_drop(move |what, _, _| above_group(what, group.as_ref()))
            .absolute()
            .left_0()
            .right_0()
            .top(px(-2.))
            .h(px(EDGE + 2.))
            .border_t_2()
            .border_color(gpui::transparent_black())
            .drag_over::<Carried>(move |s, _, _, _| s.border_color(t.info))
            .on_drop(cx.listener(move |this, carried: &Carried, window, cx| {
                if carried.group.is_some() {
                    this.order_group(carried, at.group.clone(), window, cx);
                } else {
                    let to = (at.pinned, at.group.clone(), Some(at.id.clone()));
                    this.put(&carried.threads, to, window, cx);
                }
            }))
    }

    pub(super) fn group_drag(&self, base: Stateful<Div>, part: &ListPart, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let (name, own) = (part.name.clone(), part.name.clone());
        let carried = Carried {
            threads: shown(&self.parts, &name, None),
            group: Some(name.clone()),
        };
        dragged(base, carried, &cx.entity())
            .can_drop(move |what, _, _| above_group(what, Some(&own)))
            .drag_over::<Carried>(move |s, _, _, _| s.bg(alpha(t.info, 0.16)))
            .on_drop(cx.listener(move |this, carried: &Carried, window, cx| {
                if carried.group.is_some() {
                    this.order_group(carried, Some(name.clone()), window, cx);
                } else {
                    this.picked.clear();
                    this.join(&carried.threads, Some(name.clone()), window, cx);
                    this.wake(&carried.threads, window, cx);
                }
            }))
    }

    pub(super) fn head_drop(base: Stateful<Div>, kind: ListKind, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        base.can_drop(move |what, _, _| fits(what, takes(kind, false), takes(kind, true)))
            .rounded(px(8.))
            .drag_over::<Carried>(move |s, _, _, _| s.bg(alpha(t.info, 0.16)))
            .on_drop(cx.listener(move |this, carried: &Carried, window, cx| {
                let threads = &carried.threads;
                match kind {
                    ListKind::Settled => this.settle(threads, window, cx),
                    ListKind::Pinned => this.put(threads, (true, carried.group.clone(), None), window, cx),
                    _ => this.put(threads, (false, None, None), window, cx),
                }
            }))
    }

    pub(super) fn empty_place(list: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        list.can_drop(|what, _, _| fits(what, true, true)).on_drop(cx.listener(
            |this, carried: &Carried, window, cx| {
                let bottom = this.lines.last().and_then(|line| this.reel.end(&line.key));
                let below = bottom.is_none_or(|end| window.mouse_position().y > end);
                if below && carried.group.is_none() {
                    this.picked.clear();
                    this.wake(&carried.threads, window, cx);
                    this.new_group(&carried.threads, window, cx);
                } else if below {
                    this.order_group(carried, None, window, cx);
                }
            },
        ))
    }

    pub(super) fn targets(&self, cx: &Context<Self>) -> Option<Div> {
        let held = self.carrying.as_ref()?.upgrade()?;
        let carried = held.read(cx);
        let grouped = carried.threads.iter().any(|t| t.group.is_some());
        let whole = carried.group.is_some();
        if placeable(&carried.threads).is_empty() {
            return None;
        }
        let t = Theme::of(cx);
        let target = |id: &'static str, glyph, name: &'static str| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .h(px(34.))
                .px(px(10.))
                .rounded(px(10.))
                .border_1()
                .border_dashed()
                .border_color(t.input)
                .text_size(px(12.))
                .text_color(t.muted)
                .drag_over::<Carried>(move |s, _, _, _| s.bg(alpha(t.info, 0.16)).border_color(t.info).text_color(t.fg))
                .child(icon(glyph, 13., t.muted))
                .child(name)
        };
        let new =
            target("drop-new", Icon::Plus, "New group").on_drop(cx.listener(|this, carried: &Carried, window, cx| {
                this.picked.clear();
                this.wake(&carried.threads, window, cx);
                this.new_group(&carried.threads, window, cx);
            }));
        let name = if whole { "Ungroup" } else { "Remove from group" };
        let out = target("drop-out", Icon::Close, name).on_drop(cx.listener(|this, carried: &Carried, window, cx| {
            this.picked.clear();
            let whole = carried.group.as_ref().map(|group| this.members(group, cx));
            this.join(whole.as_ref().unwrap_or(&carried.threads), None, window, cx);
        }));
        let bar = div()
            .absolute()
            .left(px(8.))
            .right(px(8.))
            .bottom(px(6.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(6.))
            .rounded(px(14.))
            .raised(cx)
            .occlude();
        Some(bar.when(!whole, |s| s.child(new)).when(grouped, |s| s.child(out)))
    }
}
