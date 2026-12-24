use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, list, px};
use shed_ui_core::page::Row;
use shed_ui_core::{Action, Block, Page, Tone};
use shed_ui_kit::{
    Icon, Kind, MONO, Side, Theme, button, dots, icon, icon_button, item, menu, meter, popover, segment, tag,
};

use super::bars::bars_card;
use super::{Pages, Spot};
use crate::base::diffs::{code_line, file_line};
use crate::base::here::View;
use crate::base::look::WIDE;
use crate::base::part::Asks;
use crate::base::stops::glyph_icon;
use crate::base::text::{code, copy_button, message, plain, safe};

const fn color(tone: Tone, t: &Theme) -> gpui::Hsla {
    match tone {
        Tone::Plain => t.muted,
        Tone::Good => t.ok,
        Tone::Warn => t.warn,
        Tone::Bad => t.bad,
        Tone::Info => t.info,
    }
}

fn centred(body: impl IntoElement) -> gpui::Div {
    div()
        .w_full()
        .px(px(24.))
        .child(div().mx_auto().w_full().max_w(px(WIDE)).child(body))
}

impl Pages {
    pub(super) fn view(&self, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let Some(page) = self.page.clone() else {
            let body = match &self.trouble {
                Some(why) => div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(12.))
                    .max_w(px(520.))
                    .child(icon(Icon::Alert, 24., t.warn))
                    .child(div().text_center().text_color(t.muted).child(why.clone()))
                    .child(
                        button("page-again", "Try again", Kind::Outline, cx)
                            .on_click(cx.listener(|this, _, window, cx| this.load(window, cx))),
                    )
                    .into_any_element(),
                None => dots("page", t.faint, cx).into_any_element(),
            };
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(body)
                .into_any_element();
        };
        let rows = list(
            self.list.clone(),
            cx.processor(|this, at, _, cx| this.page_spot(at, cx)),
        );
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(centred(self.page_top(&page, cx)))
            .child(rows.flex_1().min_h_0())
            .into_any_element()
    }

    fn page_top(&self, page: &Page, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let tabs: Vec<AnyElement> = page
            .tabs
            .iter()
            .map(|tab| {
                let place = tab.place.clone();
                segment(SharedString::from(format!("tab-{place}")), tab.name.clone(), tab.on, cx)
                    .on_click(cx.listener(move |this, _, _, cx| this.go(place.clone(), cx)))
                    .into_any_element()
            })
            .collect();
        let actions = self.some_actions("top", usize::MAX, &page.actions, 4, false, cx);
        let bare = tabs.is_empty() && actions.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .pt(px(4.))
            .pb(px(12.))
            .when(!page.about.is_empty(), |s| {
                s.child(div().text_color(t.muted).child(plain("page-about", page.about.clone())))
            })
            .when(!bare, |s| {
                s.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex().flex_1().gap(px(2.)).children(tabs))
                        .children(actions),
                )
            })
    }

    fn page_spot(&self, at: usize, cx: &Context<Self>) -> AnyElement {
        let last = at + 1 == self.spots.len();
        let body = self.spot_body(at, cx).unwrap_or_else(|| div().into_any_element());
        centred(body).when(last, |s| s.pb(px(40.))).into_any_element()
    }

    fn spot_body(&self, at: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let page = self.page.clone()?;
        let spot = *self.spots.get(at)?;
        match spot {
            Spot::File(b, f) => {
                let files = Rc::clone(self.diffs.get(&b)?);
                let file = files.get(f)?;
                let (path, open) = (file.path.clone(), !self.shut.contains(&file.path));
                let line = file_line(file, open, cx).on_click(cx.listener(move |this, _, _, cx| {
                    if !this.shut.remove(&path) {
                        this.shut.insert(path.clone());
                    }
                    this.respot();
                    cx.notify();
                }));
                Some(line.into_any_element())
            }
            Spot::Line(b, f, l) => {
                let files = Rc::clone(self.diffs.get(&b)?);
                let file = files.get(f)?;
                Some(code_line(file, file.lines.get(l)?, cx))
            }
            Spot::Block(b) => {
                let is_row = |i: Option<usize>| {
                    let block = i.and_then(|i| page.blocks.get(i));
                    matches!(block, Some(Block::Row(_)))
                };
                let ends = (!is_row(b.checked_sub(1)), !is_row(Some(b + 1)));
                Some(self.block(b, page.blocks.get(b)?, ends, cx))
            }
        }
    }

    fn block(&self, at: usize, block: &Block, ends: (bool, bool), cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        match block {
            Block::Section { title, about } => div()
                .pt(px(22.))
                .pb(px(8.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                .when(!about.is_empty(), |s| {
                    s.child(div().text_size(px(12.)).text_color(t.muted).child(about.clone()))
                })
                .into_any_element(),
            Block::Row(row) => self.page_row(at, row, ends, cx),
            Block::Markdown { .. } => {
                let blocks = self.texts.get(&at).cloned().unwrap_or_default();
                let id = u64::try_from(at).unwrap_or_default();
                div()
                    .py(px(8.))
                    .child(message(&format!("page-{id}"), &blocks, cx))
                    .into_any_element()
            }
            Block::Code { text } => Self::code_card(at, text, cx),
            Block::Bars { title, bars } => bars_card(title, bars, cx),
            Block::Diff { .. } => div().into_any_element(),
            Block::Empty { text } => div()
                .py(px(36.))
                .text_center()
                .text_color(t.faint)
                .child(text.clone())
                .into_any_element(),
        }
    }

    fn code_card(at: usize, text: &str, cx: &gpui::App) -> AnyElement {
        let t = Theme::of(cx);
        div()
            .relative()
            .my(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.border)
            .bg(t.code)
            .child(
                div()
                    .id(("page-code", at))
                    .max_h(px(420.))
                    .overflow_scroll()
                    .p(px(12.))
                    .font_family(MONO)
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .whitespace_nowrap()
                    .child(code("", text, cx)),
            )
            .child(div().absolute().top(px(5.)).right(px(5.)).child(copy_button(
                format!("page-copy-{at}"),
                text.to_owned(),
                cx,
            )))
            .into_any_element()
    }

    fn action_button(&self, id: String, action: &Action, small: bool, cx: &Context<Self>) -> AnyElement {
        let kind = match action.tone {
            Tone::Bad => Kind::Danger,
            Tone::Good | Tone::Info if !small => Kind::Primary,
            _ => Kind::Outline,
        };
        let busy = self.busy;
        let action = action.clone();
        button(SharedString::from(id), action.name.clone(), kind, cx)
            .when(small, |s| s.h(px(26.)).px(px(9.)).text_size(px(12.)))
            .when(busy, |s| s.opacity(0.5))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.act(action.clone(), window, cx);
            }))
            .into_any_element()
    }

    fn some_actions(
        &self,
        id: &'static str,
        at: usize,
        actions: &[Action],
        room: usize,
        small: bool,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let shown = if actions.len() > room { room - 1 } else { actions.len() };
        let mut out: Vec<AnyElement> = Vec::new();
        for (i, action) in actions.iter().take(shown).enumerate() {
            out.push(self.action_button(format!("{id}-{at}-{i}"), action, small, cx));
        }
        if actions.len() > shown {
            let which = format!("acts-{at}");
            let press = which.clone();
            let more =
                icon_button(("more", at), Icon::More, "More", cx).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_menu(press.clone(), cx);
                }));
            let body = self.menu(&which, cx).then(|| {
                let rest = actions.iter().skip(shown).enumerate().map(|(i, action)| {
                    let act = action.clone();
                    item(("more-act", i), None, action.name.clone(), false, cx)
                        .when(action.tone == Tone::Bad, |s| s.text_color(Theme::of(cx).bad))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.no_menu(cx);
                            this.act(act.clone(), window, cx);
                        }))
                });
                let body = menu(220., cx).children(rest);
                popover("more-menu", Side::BelowRight, body, self.closer(&which), cx)
            });
            out.push(div().relative().child(more).children(body).into_any_element());
        }
        out
    }

    fn page_row(&self, at: usize, row: &Row, ends: (bool, bool), cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let tone = color(row.tone, &t);
        let words = row_words(row, cx);
        let link = row.link.clone().filter(|l| safe(l));
        let leads = row.place.is_some() || row.thread.is_some() || link.is_some();
        let arrow = match (row.place.is_some() || row.thread.is_some(), link.is_some()) {
            (true, _) => Some(Icon::Right),
            (false, true) => Some(Icon::Out),
            _ => None,
        };
        let (place, thread) = (row.place.clone(), row.thread.clone());
        div()
            .id(("row", at))
            .flex()
            .items_center()
            .gap(px(11.))
            .px(px(14.))
            .py(px(10.))
            .min_h(px(46.))
            .border_x_1()
            .border_b_1()
            .border_color(t.border)
            .bg(t.card)
            .when(ends.0, |s| s.border_t_1().rounded_t(px(12.)))
            .when(ends.1, |s| s.rounded_b(px(12.)))
            .children(glyph_icon(row.glyph).map(|g| icon(g, 16., tone)))
            .child(words)
            .when(!row.side.is_empty(), |s| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .max_w(px(420.))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(t.faint)
                        .child(row.side.clone()),
                )
            })
            .children(self.some_actions("act", at, &row.actions, 2, true, cx))
            .children(arrow.map(|a| icon(a, 13., t.faint)))
            .when(leads, |s| {
                s.cursor_pointer()
                    .role(gpui::accesskit::Role::Link)
                    .hover(move |s| s.bg(t.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(place) = place.clone() {
                            this.go(place, cx);
                        } else if let Some(thread) = thread.clone() {
                            this.show(View::Thread(thread), cx);
                        } else if let Some(link) = &link {
                            cx.open_url(link);
                        }
                    }))
            })
            .into_any_element()
    }
}

fn row_words(row: &Row, cx: &gpui::App) -> gpui::Div {
    let t = Theme::of(cx);
    let tags = row.tags.iter().map(|x| tag(x.text.clone(), color(x.tone, &t)));
    div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(div().min_w_0().font_weight(FontWeight::MEDIUM).child(row.title.clone()))
                .children(tags),
        )
        .when(!row.about.is_empty(), |s| {
            s.child(div().text_size(px(12.)).text_color(t.muted).child(row.about.clone()))
        })
        .children(row.meter.map(|full| {
            let share = f32::from(u16::try_from(full.min(100)).unwrap_or(100)) / 100.;
            let fill = match full {
                90.. => t.bad,
                70..=89 => t.warn,
                _ => t.primary,
            };
            div().pt(px(6.)).max_w(px(360.)).child(meter(share, fill, cx))
        }))
}
