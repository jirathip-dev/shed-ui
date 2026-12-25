use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, ExternalPaths, FontWeight, MouseButton, SharedString, Stateful, Window, div, px};
use shed_ui_core::shelf::{Run, runs};
use shed_ui_core::{ShelfCall, Status, Thread, ThreadCall};
use shed_ui_kit::{Icon, Side, Theme, icon, icon_button, item, menu, popover, rule};

use super::Sidebar;
use crate::base::here::{News, View};
use crate::base::naming::{Naming, Words};
use crate::base::part::Asks;
use crate::base::text::now;

pub(super) const OPEN: &str = "Open";
pub(super) const SETTLED: &str = "Settled";
const DAY: u64 = 86_400;

/// Threads on their way to another place in the list.
#[derive(Clone)]
pub struct Carried {
    threads: Vec<Thread>,
    group: Option<String>,
}

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let title = match (&self.group, self.threads.as_slice()) {
            (Some(group), _) => group.clone(),
            (None, [one]) => one.title.clone(),
            (None, all) => format!("{} threads", all.len()),
        };
        div()
            .max_w(px(220.))
            .truncate()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .border_1()
            .border_color(t.border)
            .bg(t.popover)
            .text_color(t.fg)
            .text_size(px(13.))
            .shadow_md()
            .child(title)
    }
}

fn ids(threads: &[Thread]) -> Vec<String> {
    threads.iter().map(|t| t.id.clone()).collect()
}

pub(super) const fn urgency(thread: &Thread) -> u8 {
    match thread.status {
        Status::Approval => 4,
        _ if matches!(thread.guest, Some(1..)) => 4,
        Status::Failed => 3,
        Status::Starting | Status::Working => 2,
        Status::Idle if thread.unread => 1,
        Status::Idle => 0,
    }
}

impl Sidebar {
    pub(super) fn shelved(&self, section: &'static str, threads: &[Thread], cx: &Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        for run in runs(threads.to_vec()) {
            match &run.group {
                Some(name) => out.push(self.grouped(section, name, &run, cx)),
                None => out.extend(run.threads.iter().map(|x| self.row(section, x, cx))),
            }
        }
        out
    }

    fn grouped(&self, section: &'static str, name: &str, run: &Run, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let key = format!("{section}/{name}");
        let open = (section == OPEN) != self.own.turned.contains(&key);
        let here = self.here.read(cx).thread_id();
        let shown = run.threads.iter().filter(|x| open || here == Some(&x.id));
        let rows: Vec<AnyElement> = shown.map(|x| self.row(section, x, cx)).collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(1.))
            .child(self.heading(section, name, run, open, cx))
            .when(!rows.is_empty(), |s| {
                let line = div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .ml(px(13.))
                    .pl(px(4.))
                    .border_l_1()
                    .border_color(t.border);
                s.child(line.children(rows))
            })
            .into_any_element()
    }

    pub(super) fn head(id: &str, key: String, name: &str, open: bool, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let menu = id.to_owned();
        div()
            .id(SharedString::from(id.to_owned()))
            .group("heading")
            .relative()
            .role(gpui::accesskit::Role::Button)
            .aria_label(name.to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(28.))
            .px(px(8.))
            .rounded(px(7.))
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.turn(&key, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| this.toggle_menu(menu.clone(), cx)),
            )
            .child(icon(if open { Icon::Down } else { Icon::Right }, 12., t.faint))
    }

    fn heading(&self, section: &'static str, name: &str, run: &Run, open: bool, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let key = format!("{section}/{name}");
        let pinned = run.threads.iter().any(|x| x.pinned);
        let id = format!("group-{key}-{pinned}");
        let side = Self::group_side(run, open, cx);
        let more = Self::group_more(&id, cx);
        let body = self.menu(&id, cx).then(|| {
            let body = Self::group_menu(name, run, cx);
            popover("group-menu", Side::BelowLeft, body, self.closer(&id), cx)
        });
        let base = Self::head(&id, key, name, open, cx)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name.to_owned()),
            )
            .when(pinned, |s| s.child(icon(Icon::Pin, 11., t.faint)))
            .child(div().group_hover("heading", gpui::Styled::invisible).child(side))
            .child(
                div()
                    .absolute()
                    .right(px(5.))
                    .invisible()
                    .group_hover("heading", gpui::Styled::visible)
                    .child(more),
            )
            .children(body);
        if section == OPEN {
            Self::group_drag(base, name, run, cx)
        } else {
            base
        }
    }

    fn group_side(run: &Run, open: bool, cx: &Context<Self>) -> AnyElement {
        let urgent = run.threads.iter().max_by_key(|x| urgency(x));
        match urgent.filter(|x| !open && urgency(x) > 0) {
            Some(thread) => Self::status(thread, cx),
            None => div()
                .flex_none()
                .text_size(px(11.))
                .text_color(Theme::of(cx).faint)
                .child(run.threads.len().to_string())
                .into_any_element(),
        }
    }

    fn group_more(id: &str, cx: &Context<Self>) -> Stateful<Div> {
        let menu = id.to_owned();
        icon_button(
            SharedString::from(format!("{id}-more")),
            Icon::More,
            "Group actions",
            cx,
        )
        .size(px(20.))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.toggle_menu(menu.clone(), cx);
        }))
    }

    pub(super) fn turn(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.own.turned.remove(key) {
            self.own.turned.insert(key.to_owned());
        }
        self.remember(super::ID, &self.own, cx);
        cx.notify();
    }

    fn group_menu(name: &str, run: &Run, cx: &Context<Self>) -> Div {
        let threads = &run.threads;
        let pinned = !threads.iter().any(|x| x.pinned);
        let settled = !threads.iter().all(|x| x.settled);
        let until = (!threads.iter().all(|x| x.snoozed.is_some())).then(|| now() + DAY);
        let pin = move |thread| ThreadCall::Pin { thread, pinned };
        let settle = move |thread| ThreadCall::Settle { thread, settled };
        let snooze = move |thread| ThreadCall::Snooze { thread, until };
        let pick = |on: bool, yes: [&'static str; 2], no: &'static str| if on { yes } else { [no, ""] };
        let [pin_name, pin_said] = pick(!pinned, ["Unpin group", "Unpinned"], "Pin group");
        let [settle_name, settle_said] = pick(settled, ["Settle", "Settled"], "Bring back");
        let [snooze_name, snooze_said] = pick(until.is_some(), ["Snooze for a day", "Snoozed"], "Wake now");
        menu(210., cx)
            .child(Self::group_start(name, run, cx))
            .child(Self::mover(
                "group-pin",
                Icon::Pin,
                pin_name,
                pin_said,
                threads,
                pin,
                cx,
            ))
            .child(Self::mover(
                "group-settle",
                Icon::Check,
                settle_name,
                settle_said,
                threads,
                settle,
                cx,
            ))
            .child(Self::mover(
                "group-snooze",
                Icon::Moon,
                snooze_name,
                snooze_said,
                threads,
                snooze,
                cx,
            ))
            .child(div().py(px(4.)).child(rule(cx)))
            .children(Self::group_names(name, cx))
    }

    fn group_start(name: &str, run: &Run, cx: &Context<Self>) -> Stateful<Div> {
        let (name, project) = (name.to_owned(), run.threads.first().and_then(|x| x.project.clone()));
        item("group-new", Some(Icon::Compose), "New thread in group", false, cx).on_click(cx.listener(
            move |this, _, _, cx| {
                cx.stop_propagation();
                this.show(View::Draft(project.clone()), cx);
                this.tell_all(News::Join(name.clone()), cx);
            },
        ))
    }

    fn group_names(name: &str, cx: &Context<Self>) -> [Stateful<Div>; 2] {
        let (old, group) = (name.to_owned(), name.to_owned());
        let rename = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            let group = old.clone();
            let call = move |name| {
                let (group, name) = (group.clone(), Some(name));
                ShelfCall::Regroup { group, name }.into()
            };
            Naming::cover(&this.here, Words::rename("Rename group"), &old, call, window, cx);
        });
        let ungroup = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            let (group, name) = (group.clone(), None);
            this.tell(ShelfCall::Regroup { group, name }, window, cx);
        });
        [
            item("group-rename", Some(Icon::Edit), "Rename…", false, cx).on_click(rename),
            item("group-end", Some(Icon::Close), "Ungroup", false, cx).on_click(ungroup),
        ]
    }

    fn put(
        &mut self,
        carried: &Carried,
        to: (bool, Option<String>, Option<String>),
        window: &Window,
        cx: &Context<Self>,
    ) {
        let (pinned, group, above) = to;
        let threads = ids(&carried.threads);
        if above.as_ref().is_some_and(|id| threads.contains(id)) {
            return;
        }
        let call = ShelfCall::Put {
            threads,
            pinned,
            group,
            above,
        };
        self.shelve(&carried.threads, "", vec![call.into()], window, cx);
    }

    fn group_drag(base: Stateful<Div>, name: &str, run: &Run, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let (name, first) = (name.to_owned(), run.threads.first().cloned().unwrap_or_default());
        let carried = Carried {
            threads: run.threads.clone(),
            group: Some(name.clone()),
        };
        base.on_drag(carried, |carried, _, _, cx| cx.new(|_| carried.clone()))
            .drag_over::<Carried>(move |s, _, _, _| s.bg(t.active))
            .on_drop(cx.listener(move |this, carried: &Carried, window, cx| {
                let to = match &carried.group {
                    Some(own) => (first.pinned, Some(own.clone()), Some(first.id.clone())),
                    None => (first.pinned, Some(name.clone()), None),
                };
                this.put(carried, to, window, cx);
            }))
    }

    pub(super) fn row_drag(
        &self,
        base: Stateful<Div>,
        open: bool,
        thread: &Thread,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let carried = Carried {
            threads: self.chosen(thread, cx),
            group: None,
        };
        let id = thread.id.clone();
        let base = base
            .on_drag(carried, |carried, _, _, cx| cx.new(|_| carried.clone()))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                let paths: Vec<PathBuf> = paths.paths().to_vec();
                this.show(View::Thread(id.clone()), cx);
                this.tell_all(News::Attach(paths), cx);
            }));
        if !open {
            return base;
        }
        let t = Theme::of(cx);
        let line = div()
            .absolute()
            .top(px(-1.))
            .left(px(6.))
            .right(px(6.))
            .h(px(2.))
            .rounded_full()
            .invisible()
            .group_drag_over::<Carried>("thread", move |s| s.visible().bg(t.primary));
        let (at, first) = (thread.clone(), self.first_of(thread, cx));
        base.child(line)
            .on_drop(cx.listener(move |this, carried: &Carried, window, cx| {
                let to = match &carried.group {
                    Some(own) => (at.pinned, Some(own.clone()), first.clone()),
                    None => (at.pinned, at.group.clone(), Some(at.id.clone())),
                };
                this.put(carried, to, window, cx);
            }))
    }

    fn first_of(&self, thread: &Thread, cx: &Context<Self>) -> Option<String> {
        let group = thread.group.as_ref()?;
        let open = &self.here.read(cx).sections.open;
        let mut same = open
            .iter()
            .filter(|x| x.pinned == thread.pinned && x.group.as_ref() == Some(group));
        same.next().map(|x| x.id.clone())
    }

    pub(super) fn below(list: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        list.on_drop(cx.listener(|this, carried: &Carried, window, cx| {
            this.put(carried, (false, carried.group.clone(), None), window, cx);
        }))
    }

    pub(super) fn settle_drop(section: Div, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        section
            .rounded(px(8.))
            .drag_over::<Carried>(move |s, _, _, _| s.bg(t.hover))
            .on_drop(cx.listener(|this, carried: &Carried, window, cx| {
                let settle = |thread| ThreadCall::Settle { thread, settled: true }.into();
                let calls = ids(&carried.threads).into_iter().map(settle);
                this.shelve(&carried.threads, "Settled", calls.collect(), window, cx);
            }))
    }
}
