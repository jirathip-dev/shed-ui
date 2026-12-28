use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, Div, FontWeight, MouseButton, SharedString, Stateful, Window,
    div, px,
};
use shed_ui_core::home::{Card, Happening, Headline};
use shed_ui_core::{Action, Home as Shown, ThreadCall, Tone, fmt};
use shed_ui_kit::{Icon, ROUND, Relief, Side, Theme, icon, icon_button, item, menu, popover, rule};

use super::Home;
use crate::base::here::View;
use crate::base::look::stand_look;
use crate::base::part::{Asks, Slot, fill};
use crate::base::text::{now, safe};

const MIDDLE: f32 = 700.;
const FULL: f32 = 1_000.;
const TWO: f32 = 680.;
const TITLE: f32 = 150.;
const DAY: u64 = 86_400;

fn label(name: &'static str, count: u32, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .justify_between()
        .px(px(6.))
        .pt(px(16.))
        .pb(px(7.))
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::of(cx).muted)
        .child(name)
        .when(count > 0, |s| s.child(count.to_string()))
}

fn words(entry: &Happening, cx: &App) -> Div {
    let t = Theme::of(cx);
    let color = stand_look(entry.stand, &t).1;
    let by = entry.by.as_ref().map(|by| format!("from {by}"));
    let line = Some(entry.line.clone()).filter(|text| !text.is_empty());
    let line: Vec<String> = [Some(String::new()), line, by].into_iter().flatten().collect();
    let line = line.join(" · ");
    let why = (!entry.why.is_empty()).then(|| {
        let text = div().text_size(px(12.)).text_color(t.muted);
        text.line_clamp(2).child(entry.why.clone())
    });
    let project = (!entry.project.is_empty()).then(|| {
        div()
            .flex_none()
            .font_weight(FontWeight::SEMIBOLD)
            .child(entry.project.clone())
    });
    div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(6.))
                .children(project)
                .child(div().flex_1().min_w(px(TITLE)).child(entry.title.clone())),
        )
        .child(
            div()
                .flex()
                .text_size(px(12.))
                .text_color(t.muted)
                .child(div().flex_none().text_color(color).child(entry.word.clone()))
                .child(div().flex_1().min_w_0().truncate().child(line)),
        )
        .children(why)
}

impl Home {
    pub(super) fn view(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let here = self.here.read(cx);
        let (known, side) = (!here.snap.host.is_empty(), here.side().unwrap_or_default());
        let home = here.snap.home.clone();
        let page = div()
            .id("home-page")
            .size_full()
            .overflow_y_scroll()
            .px(px(28.))
            .pb(px(40.));
        let Some(home) = home else {
            let old = "The service is older than this app, so it has no Home yet.";
            return page
                .when(known, |s| {
                    s.child(
                        div()
                            .pt(px(90.))
                            .text_center()
                            .text_color(Theme::of(cx).muted)
                            .child(old),
                    )
                })
                .into_any_element();
        };
        let wide = f32::from(window.viewport_size().width) - side - 56. >= TWO;
        let cards: Vec<AnyElement> = home.cards.iter().map(|card| self.card(card, window, cx)).collect();
        page.child(Self::headline(&home, cx))
            .when(!home.wrong.is_empty(), |s| {
                let [left, ..] = home.more.left_out();
                let list = self.list(&home.wrong, left, cx);
                s.child(div().mx_auto().w_full().max_w(px(MIDDLE)).child(list))
            })
            .child(self.rest(&home, cards, wide, cx))
            .into_any_element()
    }

    fn rest(&self, home: &Shown, cards: Vec<AnyElement>, wide: bool, cx: &Context<Self>) -> Div {
        let part = |name, count, list: &[Happening], left| {
            (!list.is_empty()).then(|| div().child(label(name, count, cx)).child(self.list(list, left, cx)))
        };
        let [_, more_now, more_done] = home.more.left_out();
        let now = part("Now", home.count.now, &home.now, more_now);
        let done = part("Done today", home.count.done, &home.done, more_done);
        let cards = (!cards.is_empty()).then(|| div().child(label("Cards", 0, cx)).children(cards));
        let two = wide && done.is_some() && (now.is_some() || cards.is_some());
        let column = || div().flex().flex_col().min_w_0();
        let first = column().children(now).children(cards);
        let last = column().children(done);
        let all = div().mx_auto().w_full().mt(px(6.));
        if two {
            all.max_w(px(FULL))
                .flex()
                .items_start()
                .gap(px(24.))
                .child(first.flex_1())
                .child(last.flex_1())
        } else {
            all.max_w(px(MIDDLE)).child(first).child(last)
        }
    }

    fn headline(home: &Shown, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let said = &home.headline;
        let still = said.still.clone();
        let still = still.map(|text| div().font_weight(FontWeight::SEMIBOLD).child(text));
        let calm = home.calm().map(|text| div().text_color(t.muted).child(text));
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .pt(px(22.))
            .pb(px(20.))
            .child(
                div()
                    .max_w(px(MIDDLE))
                    .text_center()
                    .text_size(px(26.))
                    .line_height(px(32.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(said.text.clone()),
            )
            .children(still)
            .children(Self::wrote(said, cx))
            .children(calm)
    }

    fn wrote(said: &Headline, cx: &Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let text = said.wrote(now())?;
        let thread = said.thread.clone();
        let words = div().id("wrote").text_color(t.muted).child(text);
        let words = match thread {
            Some(thread) => words
                .role(gpui::accesskit::Role::Link)
                .tab_index(0)
                .cursor_pointer()
                .hover(move |s| s.text_color(t.fg))
                .focus_visible(move |s| s.text_color(t.fg))
                .on_click(cx.listener(move |this, _, _, cx| this.show(View::Thread(thread.clone()), cx))),
            None => words,
        };
        let actions = said.actions.iter().enumerate().map(|(i, action)| {
            let act = action.clone();
            icon_button(("headline-act", i), Icon::Close, action.name.clone(), cx)
                .size(px(20.))
                .on_click(cx.listener(move |this, _, window, cx| this.act(&act, window, cx)))
        });
        Some(div().flex().items_center().gap(px(4.)).child(words).children(actions))
    }

    fn list(&self, entries: &[Happening], left: Option<String>, cx: &Context<Self>) -> Div {
        let rows = entries.iter().enumerate().map(|(i, entry)| {
            div()
                .when(i > 0, |s| s.child(div().px(px(14.)).child(rule(cx))))
                .child(self.row(entry, cx))
        });
        let list = div()
            .flex()
            .flex_col()
            .rounded(px(ROUND))
            .raised(cx)
            .py(px(2.))
            .children(rows);
        let muted = Theme::of(cx).muted;
        let left = left.map(|text| {
            div()
                .px(px(6.))
                .pt(px(6.))
                .text_size(px(12.))
                .text_color(muted)
                .child(text)
        });
        div().child(list).children(left)
    }

    fn row(&self, entry: &Happening, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let (mark, color) = stand_look(entry.stand, &t);
        let key = format!("home-{}", entry.id);
        let leads = entry.thread.is_some() || entry.place.is_some() || entry.link.is_some();
        let (opened, menu) = (entry.clone(), key.clone());
        div()
            .id(SharedString::from(key.clone()))
            .relative()
            .role(gpui::accesskit::Role::Link)
            .aria_label(format!("{} {}, {}", entry.project, entry.title, entry.word))
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(11.))
            .pl(px(14.))
            .pr(px(8.))
            .py(px(8.))
            .rounded(px(ROUND - 2.))
            .focus_visible(move |s| s.bg(t.hover))
            .when(leads, |s| {
                s.cursor_pointer()
                    .hover(move |s| s.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.enter(&opened, cx)))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| this.toggle_menu(menu.clone(), cx)),
            )
            .child(icon(mark, 17., color))
            .child(words(entry, cx))
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(t.muted)
                    .child(fmt::ago(now(), entry.since)),
            )
            .child(self.more(&key, || self.entry_menu(entry, cx), cx))
    }

    fn more(&self, key: &str, body: impl FnOnce() -> Div, cx: &Context<Self>) -> Div {
        let menu = key.to_owned();
        let more = icon_button(SharedString::from(format!("{key}-more")), Icon::More, "Actions", cx)
            .size(px(24.))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(menu.clone(), cx);
            }));
        let open = self
            .menu(key, cx)
            .then(|| popover("home-menu", Side::BelowRight, body(), self.closer(key), cx));
        div().relative().flex_none().child(more).children(open)
    }

    fn acts(actions: &[Action], cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let bad = Theme::of(cx).bad;
        let row = |(i, action): (usize, &Action)| {
            let act = action.clone();
            item(("home-act", i), None, action.name.clone(), false, cx)
                .when(action.tone == Tone::Bad, |s| s.text_color(bad))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.act(&act, window, cx);
                }))
        };
        actions.iter().enumerate().map(row).collect()
    }

    fn entry_menu(&self, entry: &Happening, cx: &Context<Self>) -> Div {
        let place = entry.place.clone().filter(|_| entry.thread.is_some()).map(|place| {
            item("home-place", Some(Icon::Pull), "Open the pull request", false, cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.go(place.clone(), cx);
                },
            ))
        });
        let link = entry.link.clone().filter(|link| safe(link)).map(|link| {
            item("home-link", Some(Icon::Out), "Open in the browser", false, cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.no_menu(cx);
                    cx.open_url(&link);
                },
            ))
        });
        menu(210., cx)
            .children(place)
            .children(link)
            .children(self.thread_items(entry, cx))
            .children(Self::acts(&entry.actions, cx))
    }

    fn thread_items(&self, entry: &Happening, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let threads = &self.here.read(cx).snap.threads;
        let Some(thread) = entry
            .thread
            .as_ref()
            .and_then(|id| threads.iter().find(|t| t.id == *id))
        else {
            return Vec::new();
        };
        let (settled, snoozed, link) = (thread.id.clone(), thread.id.clone(), thread.link());
        let settle = cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            let (thread, settled) = (settled.clone(), true);
            this.send(ThreadCall::Settle { thread, settled }, "Settled", window, cx);
        });
        let snooze = cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            let (thread, until) = (snoozed.clone(), Some(now() + DAY));
            this.send(ThreadCall::Snooze { thread, until }, "Snoozed", window, cx);
        });
        let copy = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.no_menu(cx);
            cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
        });
        let mut out = Vec::new();
        let away = thread.can_be_put_away();
        if away && !thread.settled {
            out.push(item("home-settle", Some(Icon::Check), "Settle", false, cx).on_click(settle));
        }
        if away && thread.snoozed.is_none() {
            out.push(item("home-snooze", Some(Icon::Moon), "Snooze for a day", false, cx).on_click(snooze));
        }
        out.push(item("home-copy", Some(Icon::Copy), "Copy link", false, cx).on_click(copy));
        out
    }

    fn card(&self, card: &Card, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("card-{}", card.board.id);
        let age = fmt::ago(now(), card.board.written);
        let note = if card.about.is_empty() {
            age
        } else {
            format!("{}, {age}", card.about)
        };
        let body = fill(
            &self.here,
            &Slot::Board(format!("home-{key}"), card.board.clone(), note),
            window,
            cx,
        );
        let more = self.more(&key, || self.card_menu(card, cx), cx);
        div()
            .relative()
            .children(body)
            .child(div().absolute().top(px(17.)).right(px(9.)).child(more))
            .into_any_element()
    }

    fn card_menu(&self, card: &Card, cx: &Context<Self>) -> Div {
        let id = &card.board.thread;
        let known = self.here.read(cx).snap.threads.iter().any(|t| t.id == *id);
        let open = known.then(|| {
            let id = id.clone();
            item("card-thread", Some(Icon::Chat), "Open its thread", false, cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.show(View::Thread(id.clone()), cx);
                },
            ))
        });
        menu(190., cx).children(open).children(Self::acts(&card.actions, cx))
    }
}
