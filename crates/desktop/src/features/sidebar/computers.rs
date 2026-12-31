use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, Hsla, KeyDownEvent, Stateful, Window, div, px};
use shed_ui_core::{Light, Reach, Station, Thread, fmt};
use shed_ui_kit::{Icon, Side, Theme, breadth, icon, icon_button, item, menu, popover, rule};

use super::Sidebar;
use super::list::mark;
use crate::base::here::View;
use crate::base::part::Asks;
use crate::base::text::now;

const COMPUTERS: &str = "computers";
const SMALL: f32 = 12.;
const DOT: f32 = 7.;
const NEAR: f32 = 6.;
const GAP: f32 = 12.;
const EDGES: f32 = 54.;

/// What shows a thread: the conversation of one on a linked computer is a page.
pub fn view_of(thread: &Thread) -> View {
    let page = thread.elsewhere.as_ref().map(|there| View::Page(there.page.clone()));
    page.unwrap_or_else(|| View::Thread(thread.id.clone()))
}

fn about(one: &Station, now: u64) -> String {
    let since = one.since.map(|since| fmt::ago(now, since));
    one.about(since.as_deref())
}

fn stepped(at: Option<usize>, chosen: usize, lines: usize, down: bool) -> usize {
    at.map_or(chosen, |at| {
        if down {
            (at + 1) % lines
        } else {
            (at + lines - 1) % lines
        }
    })
}

impl Sidebar {
    fn press_computers(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.station.take().filter(|_| self.menu(COMPUTERS, cx)) else {
            self.toggle_menu(COMPUTERS, cx);
            return;
        };
        if at == 0 {
            self.choose_computer(None, cx);
        } else if let Some(one) = self.computers.all.get(at - 1) {
            self.choose_computer(Some(one.id.clone()), cx);
        } else {
            self.no_menu(cx);
            self.go("machines", cx);
        }
    }

    fn computers_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.menu(COMPUTERS, cx) {
            return;
        }
        let down = match event.keystroke.key.as_str() {
            "down" => true,
            "up" => false,
            "tab" => {
                self.no_menu(cx);
                return;
            }
            _ => return,
        };
        let all = &self.computers.all;
        let chosen = self
            .own
            .only
            .as_ref()
            .and_then(|id| all.iter().position(|s| s.id == *id));
        self.station = Some(stepped(
            self.station,
            chosen.map_or(0, |at| at + 1),
            all.len() + 2,
            down,
        ));
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn reach(&self) -> Reach {
        let only = self.own.only.clone();
        only.map_or(Reach::All, |computer| Reach::Only { computer })
    }

    pub(super) fn view_for(&self, id: &str) -> View {
        let known = self.listed().find(|t| t.id == id);
        known.map_or_else(|| View::Thread(id.to_owned()), view_of)
    }

    fn choose_computer(&mut self, only: Option<String>, cx: &mut Context<Self>) {
        self.own.only = only;
        self.remember(super::ID, &self.own, cx);
        let here = self.here.read(cx);
        let offered = here.snap.project_choices(&self.reach());
        let known = |id: &String| offered.iter().any(|p| p.id == *id);
        if !here.filter.as_ref().is_none_or(known) {
            self.here.update(cx, |here, _| here.filter = None);
        }
        self.no_menu(cx);
        self.resection(cx);
    }

    fn light(name: String, light: Light, cx: &gpui::App) -> Div {
        let t = Theme::of(cx);
        let (dot, text): (Hsla, Hsla) = match light {
            Light::Good => (t.ok, t.fg),
            Light::Trouble => (t.need, t.fg),
            Light::Off => (t.faint, t.muted),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(NEAR))
            .text_color(text)
            .child(div().flex_none().size(px(DOT)).rounded_full().bg(dot))
            .child(div().whitespace_nowrap().child(name))
    }

    pub(super) fn stations(&self, cx: &Context<Self>) -> Option<Div> {
        let all = &self.computers.all;
        if all.len() < 2 {
            return None;
        }
        let t = Theme::of(cx);
        let room = self.here.read(cx).prefs.sidebar - EDGES;
        let wide = |s: &Station| DOT + NEAR + breadth(&s.name, SMALL, FontWeight::MEDIUM, cx) + GAP;
        let names = all.iter().map(wide).sum::<f32>() - GAP <= room;
        let lights: Vec<Div> = if names {
            all.iter().map(|s| Self::light(s.name.clone(), s.light, cx)).collect()
        } else {
            vec![Self::light(self.computers.short.clone(), self.computers.light, cx)]
        };
        let line = div()
            .id(COMPUTERS)
            .role(gpui::accesskit::Role::Button)
            .aria_label("Computers")
            .aria_description(self.computers.spoken.clone())
            .tab_index(0)
            .focus_visible(move |s| s.bg(t.active))
            .flex()
            .items_center()
            .gap(px(GAP))
            .h(px(28.))
            .px(px(9.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(SMALL))
            .font_weight(FontWeight::MEDIUM)
            .hover(move |s| s.bg(t.hover))
            .children(lights)
            .child(div().flex_1())
            .child(icon(Icon::Down, 11., t.faint))
            .on_key_down(cx.listener(Self::computers_key))
            .on_click(cx.listener(|this, _, _, cx| this.press_computers(cx)));
        let open = self.menu(COMPUTERS, cx).then(|| {
            let body = self.station_menu(cx);
            popover("computers-menu", Side::BelowLeft, body, self.closer(COMPUTERS), cx)
        });
        Some(
            div()
                .relative()
                .flex_none()
                .mx(px(8.))
                .mb(px(4.))
                .child(line)
                .children(open),
        )
    }

    fn station_menu(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let aside = |text: String| div().flex_none().text_size(px(11.5)).text_color(t.muted).child(text);
        let only = self.own.only.as_ref();
        let marked = |at: usize| self.station == Some(at);
        let all = item("computer-all", None, "All computers", marked(0), cx)
            .child(aside(self.computers.short.clone()))
            .children(mark(only.is_none(), cx))
            .on_click(cx.listener(|this, _, _, cx| this.choose_computer(None, cx)));
        let rows = self.computers.all.iter().enumerate().map(|(at, one)| {
            let id = one.id.clone();
            item(format!("computer-{id}"), None, one.name.clone(), marked(at + 1), cx)
                .child(aside(about(one, now())))
                .children(mark(only == Some(&one.id), cx))
                .on_click(cx.listener(move |this, _, _, cx| this.choose_computer(Some(id.clone()), cx)))
        });
        let last = marked(self.computers.all.len() + 1);
        let page = item("computers-page", Some(Icon::Machine), "Linked computers", last, cx).on_click(cx.listener(
            |this, _, _, cx| {
                this.no_menu(cx);
                this.go("machines", cx);
            },
        ));
        menu(300., cx)
            .child(all)
            .children(rows)
            .child(div().py(px(4.)).child(rule(cx)))
            .child(page)
    }

    pub(super) fn only_there(&self, cx: &Context<Self>) -> Option<Div> {
        let only = self.own.only.as_ref()?;
        let one = self.computers.all.iter().find(|s| s.id == *only)?;
        let all = icon_button("computer-end", Icon::Close, "Show all computers", cx)
            .size(px(22.))
            .on_click(cx.listener(|this, _, _, cx| this.choose_computer(None, cx)));
        Some(Self::only_row(&one.name, all, cx))
    }

    pub(super) fn far_menu(thread: &Thread, cx: &Context<Self>) -> Div {
        let view = view_of(thread);
        let open =
            item("far-open", Some(Icon::Chat), "Open", false, cx).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.no_menu(cx);
                this.show(view.clone(), cx);
            }));
        menu(220., cx).child(open)
    }

    pub(super) fn far_shown(&self, thread: &Thread, cx: &gpui::App) -> bool {
        let page = thread.elsewhere.as_ref().map(|there| there.page.as_str());
        page.is_some() && self.here.read(cx).page_place() == page
    }

    pub(super) fn current(&self, cx: &gpui::App) -> Option<String> {
        let own = self.here.read(cx).thread_id().map(str::to_owned);
        own.or_else(|| self.listed().find(|t| self.far_shown(t, cx)).map(|t| t.id.clone()))
    }

    pub(super) fn far(&self, id: &str) -> bool {
        self.listed().any(|t| t.id == id && t.elsewhere.is_some())
    }
}

pub(crate) fn row_place(thread: &Thread, place: String) -> String {
    let there = thread.elsewhere.as_ref().map(|there| there.name.clone());
    let parts = [there, Some(place).filter(|place| !place.is_empty())];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

pub(crate) fn row_menu_button(thread: &Thread) -> &'static str {
    if thread.elsewhere.is_none() {
        "Settle, snooze, group and more"
    } else {
        "Open"
    }
}

pub(crate) fn drags(
    thread: &Thread,
    row: Stateful<Div>,
    own: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> Stateful<Div> {
    if thread.elsewhere.is_some() { row } else { own(row) }
}

#[cfg(test)]
mod tests {
    use shed_ui_core::{Elsewhere, Station, Thread};

    use super::{about, row_menu_button, row_place, stepped, view_of};
    use crate::base::here::View;

    fn there() -> Thread {
        let elsewhere = Elsewhere {
            name: "Studio".into(),
            page: "far/c1/t1".into(),
            ..Elsewhere::default()
        };
        Thread {
            id: "t1".into(),
            elsewhere: Some(elsewhere),
            ..Thread::default()
        }
    }

    #[test]
    fn the_arrows_start_at_the_chosen_computer_and_go_round() {
        assert_eq!((stepped(None, 2, 4, true), stepped(None, 0, 4, false)), (2, 0));
        assert_eq!((stepped(Some(2), 0, 4, true), stepped(Some(3), 0, 4, true)), (3, 0));
        assert_eq!((stepped(Some(1), 2, 4, false), stepped(Some(0), 2, 4, false)), (0, 3));
    }

    #[test]
    fn a_sleeping_computer_says_since_when() {
        let asleep = Station {
            words: "asleep".into(),
            since: Some(1_000),
            ..Station::default()
        };
        assert_eq!(about(&asleep, 1_180), "asleep 3m");
    }

    #[test]
    fn a_thread_of_another_computer_opens_as_a_page_and_names_it() {
        assert_eq!(view_of(&there()), View::Page("far/c1/t1".into()));
        let here = Thread {
            id: "t2".into(),
            ..Thread::default()
        };
        assert_eq!(view_of(&here), View::Thread("t2".into()));
        assert_eq!(row_place(&there(), "harbour".into()), "Studio · harbour");
        assert_eq!(row_place(&there(), String::new()), "Studio");
        assert_eq!(row_menu_button(&there()), "Open");
        assert_eq!(row_place(&Thread::default(), "atlas".into()), "atlas");
    }
}
