use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    Context, Div, Entity, Focusable as _, FontWeight, MouseButton, SharedString, Stateful, Subscription, Window, div,
    px,
};
use shed_ui_core::{ListOrder, ListPart, ShelfCall, Thread, ThreadCall};
use shed_ui_kit::{
    Field, FieldEvent, Icon, Relief, Side, Theme, breadth, icon, icon_button, item, menu, menu_label, popover, rule,
};

use super::Sidebar;
use super::carry::ids;
use super::lines::{free_name, is_open, key, placeable, rename, shown, shows, still_here};
use crate::base::here::{News, View};
use crate::base::look::{field, project_badge};
use crate::base::naming::{Naming, Words};
use crate::base::part::Asks;
use crate::base::text::now;

const DAY: u64 = 86_400;
const BADGE: f32 = 15.;
const NEAR: f32 = 3.;
const GAP: f32 = 6.;
const AROUND: f32 = 68.;
const BADGES: usize = 4;
const PATIENCE: Duration = Duration::from_secs(6);

pub(super) struct Renaming {
    group: String,
    field: Entity<Field>,
    waits: Option<Instant>,
    _held: Subscription,
}

fn tomorrow(thread: String) -> ThreadCall {
    let until = Some(now() + DAY);
    ThreadCall::Snooze { thread, until }
}

fn beside_name(room: f32, repos: usize) -> usize {
    let wide = |count: u16| GAP + f32::from(count) * (BADGE + NEAR) - NEAR;
    let fits = (1_u16..)
        .take(BADGES.min(repos))
        .take_while(|count| wide(*count) <= room);
    fits.count()
}

impl Sidebar {
    pub(super) fn groups(&self, cx: &gpui::App) -> Vec<String> {
        let session = self.here.read(cx).session.clone();
        session.map_or_default(|s| s.store().groups())
    }

    pub(super) fn members(&self, group: &str, cx: &gpui::App) -> Vec<Thread> {
        let session = self.here.read(cx).session.as_ref();
        session.map_or_default(|session| session.store().members(group))
    }

    fn on_show(&self, group: &str) -> Vec<Thread> {
        let fixed = self.fixed.as_ref().filter(|(own, _)| own == group);
        shown(&self.parts, group, fixed.map(|(_, ids)| ids))
    }

    fn open_group(&mut self, group: &str, cx: &mut Context<Self>) {
        let now = shown(&self.parts, group, None);
        self.fixed = Some((group.to_owned(), ids(&now).into_iter().collect()));
        self.toggle_menu(format!("group-{group}"), cx);
    }

    pub(super) fn new_group(&mut self, threads: &[Thread], window: &mut Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        let threads = &placeable(threads)[..];
        if threads.is_empty() {
            return;
        }
        let name = free_name(&self.groups(cx));
        self.join(threads, Some(name.clone()), window, cx);
        self.name_group(&name, threads.iter().any(shows), window, cx);
    }

    pub(super) fn join(&mut self, threads: &[Thread], group: Option<String>, window: &Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        let threads = &placeable(threads)[..];
        if threads.is_empty() {
            return;
        }
        if let Some(name) = group.as_ref().filter(|name| !self.groups(cx).contains(name)) {
            self.own.folds.remove(&format!("Group/{name}"));
        }
        let said = if group.is_none() { "Removed from group" } else { "" };
        let call = ShelfCall::Join {
            threads: ids(threads),
            group,
        };
        self.shelve(threads, said, vec![call.into()], window, cx);
        cx.notify();
    }

    fn name_group(&mut self, group: &str, listed: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        if !listed || self.order() != ListOrder::State {
            let old = group.to_owned();
            let call = move |name| {
                let (group, name) = (old.clone(), Some(name));
                ShelfCall::Regroup { group, name }.into()
            };
            let words = Words {
                title: "Name the group",
                hint: "Name",
                ok: "Done",
            };
            Naming::cover(&self.here, words, group, call, window, cx);
            return;
        }
        let field = field("Name of the group", group, false, cx);
        self.renaming = Some(Renaming {
            group: group.to_owned(),
            _held: cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
                FieldEvent::Submit => this.named(window, cx),
                FieldEvent::Escape => this.end_naming(window, cx),
                _ => {}
            }),
            field,
            waits: Some(Instant::now()),
        });
        window.focus(&self.focus, cx);
        self.write_name(window, cx);
    }

    pub(super) fn write_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = self.renaming.as_mut() else { return };
        let Some(since) = own.waits else { return };
        if since.elapsed() > PATIENCE {
            self.renaming = None;
            return;
        }
        let key = format!("Group/{}", own.group);
        if self.lines.iter().any(|line| line.key == key) {
            own.waits = None;
            let focus = own.field.focus_handle(cx);
            self.reel.reveal(&key);
            window.focus(&focus, cx);
            cx.notify();
        }
    }

    fn named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = &self.renaming else { return };
        let (group, name) = (own.group.clone(), own.field.read(cx).text().trim().to_owned());
        if !name.is_empty() && name != group {
            if self.groups(cx).contains(&name) {
                self.notice("There is a group with that name already", false, cx);
                return;
            }
            rename(&mut self.own.folds, &group, &name);
            self.remember(super::ID, &self.own, cx);
            let name = Some(name);
            self.tell(ShelfCall::Regroup { group, name }, window, cx);
        }
        self.end_naming(window, cx);
    }

    fn end_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming = None;
        window.blur(cx);
        cx.notify();
    }

    fn name_field(&self, part: &ListPart, cx: &Context<Self>) -> Option<Div> {
        let own = self.renaming.as_ref().filter(|own| own.group == part.name)?;
        let field = div()
            .flex_1()
            .min_w_0()
            .px(px(7.))
            .py(px(3.))
            .rounded(px(7.))
            .sunk(cx)
            .child(own.field.clone())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.named(window, cx)));
        Some(field)
    }

    fn badges(&self, part: &ListPart, cx: &Context<Self>) -> Option<Div> {
        let small = |count: u32| breadth(&count.to_string(), 11.5, FontWeight::NORMAL, cx);
        let works = if part.working > 0 {
            small(part.working) + 16.
        } else {
            0.
        };
        let name = breadth(&part.name, 13., FontWeight::SEMIBOLD, cx);
        let room = self.here.read(cx).prefs.sidebar - AROUND - small(part.count) - works - name;
        let shown = beside_name(room, part.repos.len());
        let all = part.repos.iter().take(shown);
        let all = all.map(|repo| project_badge(&repo.name, BADGE, cx));
        (shown > 0).then(|| div().flex().flex_none().gap(px(NEAR)).children(all))
    }

    fn group_name(part: &ListPart) -> Div {
        let name = div().min_w_0().font_weight(FontWeight::SEMIBOLD);
        name.child(part.name.clone())
    }

    pub(super) fn group_head(&self, part: &ListPart, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let key = key(part);
        let open = is_open(part, &self.own.folds);
        let menu_here = format!("group-{}", part.name);
        let repos: Vec<&str> = part.repos.iter().map(|r| r.name.as_str()).collect();
        let naming = self.name_field(part, cx);
        let badges = self.badges(part, cx);
        let works = (part.working > 0).then(|| {
            let dot = div().size(px(6.)).rounded_full().bg(t.info);
            let row = div().flex().flex_none().items_center().gap(px(4.)).text_color(t.info);
            row.child(dot).child(part.working.to_string())
        });
        let body = self.menu(&menu_here, cx).then(|| {
            let body = self.group_menu(part, cx);
            popover("group-menu", Side::BelowLeft, body, self.closer(&menu_here), cx)
        });
        let right = part.name.clone();
        let base = div()
            .id(SharedString::from(key.clone()))
            .group("heading")
            .relative()
            .role(gpui::accesskit::Role::Button)
            .aria_expanded(open)
            .aria_label(format!(
                "{}, {} threads, {} working, in {}",
                part.name,
                part.count,
                part.working,
                repos.join(", ")
            ))
            .flex()
            .items_center()
            .gap(px(6.))
            .min_h(px(32.))
            .py(px(4.))
            .px(px(8.))
            .rounded(px(9.))
            .cursor_pointer()
            .text_size(px(13.))
            .hover(move |s| s.bg(t.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.turn(&key, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| this.open_group(&right, cx)),
            )
            .child(icon(if open { Icon::Down } else { Icon::Right }, 12., t.faint));
        let base = match naming {
            Some(field) => base.child(field),
            None => base
                .child(Self::group_name(part))
                .children(badges)
                .child(div().flex_1())
                .child(Self::counts(part.count, works, cx))
                .child(Self::more(&part.name, cx)),
        };
        self.group_drag(base.children(body), part, cx)
    }

    fn counts(count: u32, works: Option<Div>, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.5))
            .group_hover("heading", gpui::Styled::invisible)
            .children(works)
            .child(div().text_color(Theme::of(cx).faint).child(count.to_string()))
    }

    fn more(group: &str, cx: &Context<Self>) -> Div {
        let own = group.to_owned();
        let more = icon_button(
            SharedString::from(format!("group-{group}-more")),
            Icon::More,
            "Group actions",
            cx,
        )
        .size(px(22.))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.open_group(&own, cx);
        }));
        div()
            .absolute()
            .right(px(5.))
            .invisible()
            .group_hover("heading", gpui::Styled::visible)
            .child(more)
    }

    fn group_menu(&self, part: &ListPart, cx: &Context<Self>) -> Div {
        let threads = self.on_show(&part.name);
        let here = still_here(&threads);
        let pinned = !threads.iter().all(|t| t.pinned);
        let pin = move |thread| ThreadCall::Pin { thread, pinned };
        let settle = |thread| ThreadCall::Settle { thread, settled: true };
        let (pin_name, pin_said) = if pinned {
            ("Pin group", "")
        } else {
            ("Unpin group", "Unpinned")
        };
        let (name, project) = (part.name.clone(), part.threads.first().and_then(|t| t.project.clone()));
        let new = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
            cx.stop_propagation();
            this.show(View::Draft(project.clone()), cx);
            this.tell_all(News::Join(name.clone()), cx);
        });
        let old = part.name.clone();
        let rename = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
            cx.stop_propagation();
            this.name_group(&old, true, window, cx);
        });
        let group = part.name.clone();
        let ungroup = cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
            cx.stop_propagation();
            let whole = this.members(&group, cx);
            this.join(&whole, None, window, cx);
        });
        menu(210., cx)
            .child(item("group-new", Some(Icon::Compose), "New thread in group", false, cx).on_click(new))
            .child(Self::mover(
                "group-pin",
                Icon::Pin,
                pin_name,
                pin_said,
                &threads,
                pin,
                cx,
            ))
            .child(Self::mover(
                "group-settle",
                Icon::Check,
                "Settle",
                "Settled",
                &here,
                settle,
                cx,
            ))
            .child(Self::mover(
                "group-snooze",
                Icon::Moon,
                "Snooze for a day",
                "Snoozed",
                &here,
                tomorrow,
                cx,
            ))
            .child(div().py(px(4.)).child(rule(cx)))
            .child(item("group-rename", Some(Icon::Edit), "Rename", false, cx).on_click(rename))
            .child(item("group-end", Some(Icon::Close), "Ungroup", false, cx).on_click(ungroup))
    }

    pub(super) fn group_list(&self, threads: &[Thread], back: Option<String>, cx: &Context<Self>) -> Div {
        let own = |name: &String| threads.iter().all(|t| t.group.as_ref() == Some(name));
        let put = |group: Option<String>| {
            let threads = threads.to_vec();
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                this.picked.clear();
                this.join(&threads, group.clone(), window, cx);
            })
        };
        let groups = self.groups(cx).into_iter().filter(|name| !own(name));
        let rows = groups.map(|name| {
            let id = SharedString::from(format!("join-{name}"));
            item(id, Some(Icon::Folder), name.clone(), false, cx).on_click(put(Some(name)))
        });
        let rows: Vec<_> = rows.collect();
        let all = threads.to_vec();
        let new = item("join-new", Some(Icon::Plus), "New group", false, cx).on_click(cx.listener(
            move |this, _, window, cx| {
                cx.stop_propagation();
                this.picked.clear();
                this.new_group(&all, window, cx);
            },
        ));
        let grouped = threads.iter().any(|t| t.group.is_some());
        let head = match back {
            Some(to) => item("groups-back", Some(Icon::Back), "Put in a group", false, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(to.clone(), cx)))
                .into_any_element(),
            None => menu_label("Put in a group", cx).into_any_element(),
        };
        menu(230., cx)
            .child(head)
            .children(rows)
            .child(div().py(px(4.)).child(rule(cx)))
            .child(new)
            .when(grouped, |s| {
                s.child(item("join-none", Some(Icon::Close), "Remove from group", false, cx).on_click(put(None)))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::beside_name;

    #[test]
    fn only_as_many_badges_stand_beside_a_name_as_leave_it_whole() {
        assert_eq!(
            [90., 75., 74.9, 57., 39., 21., 20.9, -40.].map(|room| beside_name(room, 9)),
            [4, 4, 3, 3, 2, 1, 0, 0]
        );
        assert_eq!([0, 1, 2].map(|repos| beside_name(500., repos)), [0, 1, 2]);
    }
}
