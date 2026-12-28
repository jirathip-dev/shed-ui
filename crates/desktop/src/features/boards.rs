use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, FontWeight, Hsla, SharedString, Stateful, Window, div, px};
use shed_ui_core::{Board, BoardCall, Poke, Push, Slab};
use shed_ui_kit::{Icon, Kind, ROUND, Relief, Theme, button, icon, icon_button, meter};

use crate::base::feature::Feature;
use crate::base::here::Here;
use crate::base::look::color;
use crate::base::part::{Asks, Part, Slot, open};

pub(crate) const FEATURE: Feature = Feature::new(open::<Boards>);

const WIDE: f32 = 380.;

/// The widgets agents made, as cards in their threads.
pub struct Boards {
    here: Entity<Here>,
}

impl Asks for Boards {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Boards {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Board(..))
    }

    fn slot(&mut self, slot: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Slot::Board(key, board, note) = slot else {
            return None;
        };
        Some(Self::card(key, board, note, cx).into_any_element())
    }
}

fn sides(name: &str, value: &str, tone: Hsla, cx: &App) -> Div {
    div()
        .flex()
        .justify_between()
        .gap(px(12.))
        .child(div().text_color(Theme::of(cx).muted).child(name.to_owned()))
        .child(
            div()
                .text_color(tone)
                .font_weight(FontWeight::MEDIUM)
                .child(value.to_owned()),
        )
}

fn ticked(id: SharedString, name: &str, on: bool, cx: &App) -> Stateful<Div> {
    let t = Theme::of(cx);
    let square = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(16.))
        .rounded(px(5.))
        .border_1()
        .border_color(if on { t.primary } else { t.faint })
        .when(on, |s| s.bg(t.primary).child(icon(Icon::Check, 11., t.on_primary)));
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .child(square)
        .child(
            div()
                .when(on, |s| s.text_color(t.faint).line_through())
                .child(name.to_owned()),
        )
}

impl Boards {
    fn poke(board: &Board, at: u32, name: &str, poke: Poke) -> BoardCall {
        BoardCall::Poke {
            board: board.id.clone(),
            at,
            name: name.to_owned(),
            poke,
        }
    }

    fn counter(id: &str, name: &str, count: i64, change: impl Fn(i32) -> BoardCall, cx: &Context<Self>) -> Div {
        let step = |glyph: Icon, about: &str, by: i32| {
            let call = change(by);
            icon_button(
                SharedString::from(format!("{id}{by}")),
                glyph,
                format!("{about} {name}"),
                cx,
            )
            .size(px(22.))
            .on_click(cx.listener(move |this, _, window, cx| this.tell(call.clone(), window, cx)))
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().flex_1().child(name.to_owned()))
            .child(step(Icon::Minus, "Fewer", -1))
            .child(
                div()
                    .min_w(px(24.))
                    .text_center()
                    .font_weight(FontWeight::MEDIUM)
                    .child(count.to_string()),
            )
            .child(step(Icon::Plus, "More", 1))
    }

    fn part(key: &str, board: &Board, at: u32, part: &Slab, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let id = format!("{key}-{}-{at}", board.id);
        let said = |tone| match color(tone, &t) {
            plain if plain == t.muted => t.fg,
            tone => tone,
        };
        match part {
            Slab::Text { text, big, tone } => div()
                .text_color(said(*tone))
                .when(*big, |s| s.text_size(px(20.)).font_weight(FontWeight::SEMIBOLD))
                .child(text.clone())
                .into_any_element(),
            Slab::Fact { name, value, tone } => sides(name, value, said(*tone), cx).into_any_element(),
            Slab::Gauge {
                name,
                percent,
                about,
                tone,
            } => {
                let side = if about.is_empty() {
                    format!("{percent}%")
                } else {
                    about.clone()
                };
                let share = f32::from(u16::try_from(*percent).unwrap_or(100)) / 100.;
                let fill = color(*tone, &t);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(sides(name, &side, t.fg, cx))
                    .child(meter(share, fill, cx))
                    .into_any_element()
            }
            Slab::Check { name, on } => {
                let call = Self::poke(board, at, name, Poke::Tick(!on));
                ticked(id.into(), name, *on, cx)
                    .on_click(cx.listener(move |this, _, window, cx| this.tell(call.clone(), window, cx)))
                    .into_any_element()
            }
            Slab::Count { name, count } => {
                let change = |by| Self::poke(board, at, name, Poke::Add(by));
                Self::counter(&id, name, *count, change, cx).into_any_element()
            }
            Slab::Button { name, push } => {
                let call = BoardCall::Push {
                    board: board.id.clone(),
                    at,
                    name: name.clone(),
                };
                let push = push.clone();
                button(SharedString::from(id), name.clone(), Kind::Outline, cx)
                    .on_click(cx.listener(move |this, _, window, cx| match &push {
                        Push::Open(url) => cx.open_url(url),
                        Push::Say(_) | Push::Run(_) => this.tell(call.clone(), window, cx),
                    }))
                    .into_any_element()
            }
        }
    }

    fn card(key: &str, board: &Board, note: &str, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let parts = (0_u32..).zip(&board.parts);
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon(Icon::Phone, 14., t.faint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .child(board.title.clone()),
            )
            .when(!note.is_empty(), |s| {
                let note = div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(t.muted)
                    .child(note.to_owned());
                s.child(note.pr(px(26.)))
            });
        div()
            .flex()
            .flex_col()
            .gap(px(9.))
            .my(px(6.))
            .p(px(14.))
            .w_full()
            .when(note.is_empty(), |s| s.max_w(px(WIDE)))
            .rounded(px(ROUND))
            .raised(cx)
            .child(head)
            .children(parts.map(|(at, part)| Self::part(key, board, at, part, cx)))
    }
}
