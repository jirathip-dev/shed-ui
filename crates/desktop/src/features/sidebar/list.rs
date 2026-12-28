use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Stateful, Window, div, px};
use shed_ui_core::{ListKind, ListOrder, ListPart, Thread};
use shed_ui_kit::{Icon, Relief, Side, Theme, icon, icon_button, item, menu, menu_label, popover, rule};

use super::Sidebar;
use super::lines::{Line, What, folds, is_open, key, lines, placeable};
use crate::base::part::Asks;
use crate::base::spots::Spots;

const ORDER: &str = "order";

impl Sidebar {
    pub(super) const fn order(&self) -> ListOrder {
        match (self.own.order, self.own.by_project) {
            (Some(order), _) => order,
            (None, true) => ListOrder::Project,
            (None, false) => ListOrder::State,
        }
    }

    pub(super) fn set_order(&mut self, order: ListOrder, cx: &mut Context<Self>) {
        self.own.order = Some(order);
        self.remember(super::ID, &self.own, cx);
        self.no_menu(cx);
        self.resection(cx);
    }

    pub(super) fn relist(&mut self, cx: &mut Context<Self>) {
        let here = self.here.read(cx).thread_id().map(str::to_owned);
        self.lines = lines(&self.parts, &self.own.folds, here.as_deref());
        self.reel.set(self.lines.iter().map(|line| line.key.clone()).collect());
        cx.notify();
    }

    pub(super) fn turn(&mut self, key: &str, cx: &mut Context<Self>) {
        let part = self.parts.iter().find(|part| super::lines::key(part) == key);
        if let Some(open) = part.map(|part| is_open(part, &self.own.folds)) {
            self.own.folds.insert(key.to_owned(), !open);
            self.remember(super::ID, &self.own, cx);
            self.relist(cx);
        }
    }

    pub(super) fn listed(&self) -> impl Iterator<Item = &Thread> {
        self.parts.iter().flat_map(|part| &part.threads)
    }

    pub(super) fn in_sight(&self) -> impl Iterator<Item = &Thread> {
        self.lines.iter().filter_map(|line| match line.what {
            What::Row(part, row) => self.parts.get(part)?.threads.get(row),
            _ => None,
        })
    }

    pub(super) fn note_spots(&self, cx: &mut Context<Self>) {
        let named = |key: &str| {
            let line = self.lines.iter().find(|line| line.key == key)?;
            match line.what {
                What::Row(part, row) => Some(self.parts.get(part)?.threads.get(row)?.title.clone()),
                What::Head(part) => Some(self.parts.get(part)?.name.clone()),
                What::Title(_) => None,
            }
        };
        let wanted = cx.default_global::<Spots>().wanted.take();
        let is = |line: &&Line| wanted.is_some() && named(&line.key) == wanted;
        if let Some(line) = self.lines.iter().find(is) {
            self.reel.reveal(&line.key);
        }
        let all = self.reel.middles().filter_map(|(key, at)| Some((named(key)?, at)));
        let places = all.collect();
        cx.set_global(Spots { places, wanted: None });
    }

    pub(super) fn list(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let row = cx.processor(|this: &mut Self, at, _: &mut Window, cx| this.line(at, cx));
        let empty = self.lines.is_empty().then(|| self.nothing(cx));
        let list = div()
            .id("threads")
            .track_focus(&self.focus)
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .children(empty)
            .child(self.reel.draw(row).flex_1().min_h_0().w_full())
            .children(self.targets(cx));
        Self::keys(Self::empty_place(list, cx), cx)
    }

    fn line(&self, at: usize, cx: &Context<Self>) -> AnyElement {
        let Some(line) = self.lines.get(at) else {
            return div().into_any_element();
        };
        let body = match line.what {
            What::Title(title) => Self::title(title, cx).into_any_element(),
            What::Head(part) => self
                .parts
                .get(part)
                .map_or_else(|| div().into_any_element(), |part| self.head(part, cx)),
            What::Row(part, row) => {
                let part = self.parts.get(part);
                let row = part.and_then(|part| Some(self.row(part, part.threads.get(row)?, cx)));
                row.unwrap_or_else(|| div().into_any_element())
            }
        };
        let on = self.in_list && self.cursor.as_ref() == Some(&line.key);
        let t = Theme::of(cx);
        let edge = if on { t.info } else { gpui::transparent_black() };
        div()
            .px(px(8.))
            .pb(px(1.))
            .child(div().rounded(px(11.)).border_1().border_color(edge).child(body))
            .into_any_element()
    }

    fn title(title: impl Into<SharedString>, cx: &Context<Self>) -> Div {
        div()
            .px(px(8.))
            .pt(px(10.))
            .pb(px(3.))
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(Theme::of(cx).muted)
            .child(title.into())
    }

    fn head(&self, part: &ListPart, cx: &Context<Self>) -> AnyElement {
        match part.kind {
            ListKind::Group => self.group_head(part, cx).into_any_element(),
            ListKind::Project => self.project_head(part, cx).into_any_element(),
            kind if folds(kind) => self.shut_head(part, cx).into_any_element(),
            _ => Self::plain_head(part, cx).into_any_element(),
        }
    }

    fn plain_head(part: &ListPart, cx: &Context<Self>) -> Stateful<Div> {
        let base = Self::title(part.name.clone(), cx).id(SharedString::from(key(part)));
        Self::head_drop(base, part.kind, cx)
    }

    fn shut_head(&self, part: &ListPart, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let key = key(part);
        let open = is_open(part, &self.own.folds);
        let base = div()
            .id(SharedString::from(key.clone()))
            .role(gpui::accesskit::Role::Button)
            .aria_label(format!("{}, {}", part.name, part.count))
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(5.))
            .mt(px(8.))
            .px(px(8.))
            .h(px(26.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.muted)
            .hover(move |s| s.bg(t.hover))
            .child(format!("{} {}", part.name, part.count))
            .child(icon(if open { Icon::Down } else { Icon::Right }, 12., t.faint))
            .on_click(cx.listener(move |this, _, _, cx| this.turn(&key, cx)));
        Self::head_drop(base, part.kind, cx)
    }

    pub(super) fn label(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let here = self.here.read(cx);
        let project = here.filter.as_deref().and_then(|id| here.project(id));
        let project = project.map_or_default(|p| format!(" · {}", p.name));
        let name = format!("{}{project}", self.order().name());
        let trigger = div()
            .id("list-order")
            .role(gpui::accesskit::Role::Button)
            .aria_label(format!("Order of the list, {name}"))
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(5.))
            .max_w_full()
            .min_h(px(24.))
            .px(px(8.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.muted)
            .hover(move |s| s.bg(t.hover).text_color(t.fg))
            .focus_visible(move |s| s.bg(t.active))
            .child(div().min_w_0().child(name))
            .child(icon(Icon::Down, 11., t.faint))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(ORDER, cx)));
        let body = self.menu(ORDER, cx).then(|| {
            let body = self.order_menu(cx);
            popover("order-menu", Side::BelowLeft, body, self.closer(ORDER), cx)
        });
        let trigger = div().relative().max_w_full().child(trigger).children(body);
        div()
            .flex()
            .flex_none()
            .mt(px(10.))
            .mb(px(2.))
            .px(px(8.))
            .child(trigger)
    }

    fn order_menu(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let mark = |on: bool| on.then(|| icon(Icon::Check, 13., t.muted));
        let orders = ListOrder::ALL.map(|order| {
            let on = self.order() == order;
            item(order.name(), None, order.name(), false, cx)
                .children(mark(on))
                .on_click(cx.listener(move |this, _, _, cx| this.set_order(order, cx)))
        });
        let choose = |id: Option<String>| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                this.here.update(cx, |here, _| here.filter.clone_from(&id));
                this.no_menu(cx);
                this.resection(cx);
            })
        };
        let here = self.here.read(cx);
        let all = item("filter-all", None, "All projects", false, cx).children(mark(here.filter.is_none()));
        let rows = here.snap.choices().map(|p| {
            let on = here.filter.as_ref() == Some(&p.id);
            item(format!("filter-{}", p.id), None, p.name.clone(), false, cx)
                .children(mark(on))
                .on_click(choose(Some(p.id.clone())))
        });
        menu(220., cx)
            .children(orders)
            .child(div().py(px(4.)).child(rule(cx)))
            .child(menu_label("Project", cx))
            .child(all.on_click(choose(None)))
            .children(rows)
    }

    fn nothing(&self, cx: &gpui::App) -> Div {
        let text = if self.search.read(cx).text().is_empty() {
            "No threads yet"
        } else {
            "No thread matches"
        };
        let t = Theme::of(cx);
        div().px(px(18.)).py(px(18.)).text_color(t.faint).child(text)
    }

    pub(super) fn picked_bar(&self, cx: &Context<Self>) -> Option<Div> {
        let first = self.listed().find(|t| self.picked.contains(&t.id))?;
        let id = "groups-picked";
        let threads = self.chosen(first);
        let count = placeable(&threads).len();
        let body = self.menu(id, cx).then(|| {
            let body = self.group_list(&threads, None, cx);
            popover(id, Side::AboveLeft, body, self.closer(id), cx)
        });
        let put = item("picked-group", Some(Icon::Folder), "Put in a group", false, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(id, cx)));
        let done = icon_button("picked-done", Icon::Close, "Done", cx).size(px(24.));
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .mx(px(8.))
            .mt(px(4.))
            .p(px(4.))
            .pl(px(10.))
            .rounded(px(12.))
            .raised(cx)
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .text_color(Theme::of(cx).muted)
                    .child(format!("{count} chosen")),
            )
            .child(div().relative().child(put).children(body))
            .child(done.on_click(cx.listener(|this, _, _, cx| {
                this.picked.clear();
                cx.notify();
            })));
        Some(bar)
    }
}
