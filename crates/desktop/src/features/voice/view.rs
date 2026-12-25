use gpui::prelude::*;
use gpui::{Context, Div, Stateful, div, px};
use shed_ui_kit::{Icon, Kind, Theme, alpha, button, dots, icon, icon_button, meter};

use super::{Goal, Hearing, PACES, Stage, Voice, Way};
use crate::base::here::News;
use crate::base::part::Asks;

impl Voice {
    pub(super) fn mic_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let t = Theme::of(cx);
        if !self.own.dictation {
            return None;
        }
        let on = self.hearing.as_ref().is_some_and(|h| matches!(h.goal, Goal::Prompt));
        let (glyph, name) = if on {
            (Icon::Stop, "Stop and write it down (⇧⌘D)")
        } else {
            (Icon::Mic, "Dictate (⇧⌘D)")
        };
        let mic = icon_button("dictate", glyph, name, cx)
            .size(px(30.))
            .rounded_full()
            .when(on, |s| s.bg(alpha(t.bad, 0.16)));
        Some(mic.on_click(cx.listener(|this, _, window, cx| this.dictate(window, cx))))
    }

    pub(super) fn prompt_view(&self, cx: &Context<Self>) -> Option<Div> {
        let hearing = self.hearing.as_ref().filter(|h| matches!(h.goal, Goal::Prompt))?;
        Some(self.hearing_view(hearing, cx).border_b_1())
    }

    pub(super) fn over(&self, cx: &Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let hearing = self.hearing.as_ref().filter(|h| matches!(h.goal, Goal::Field(_)))?;
        let pill = self
            .hearing_view(hearing, cx)
            .w(px(460.))
            .rounded(px(14.))
            .border_1()
            .bg(t.card)
            .shadow_lg();
        Some(
            div()
                .absolute()
                .bottom(px(24.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(pill.occlude()),
        )
    }

    pub(super) fn hearing_view(&self, hearing: &Hearing, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let text = match (hearing.stage, hearing.text.is_empty()) {
            (_, false) => hearing.text.clone(),
            (Stage::Starting, true) => "Starting the microphone".into(),
            (Stage::Loading, true) => "Getting the speech model; this happens once".into(),
            (Stage::Listening, true) if hearing.tape.is_some() => "Recording".into(),
            (Stage::Listening, true) => "Listening".into(),
            (Stage::Finishing, true) if self.own.way == Way::Service => "The speech service writes it down".into(),
            (Stage::Finishing, true) => "Writing it down".into(),
        };
        let live = hearing.stage == Stage::Listening;
        let bars = [0.5, 1., 0.7].map(|k: f32| {
            let height = (hearing.level * k).mul_add(14., 4.);
            div().w(px(3.)).h(px(height)).rounded_full().bg(t.bad)
        });
        let mark = if live {
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .w(px(16.))
                .children(bars)
                .into_any_element()
        } else {
            dots("hearing", t.faint, cx).into_any_element()
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .py(px(10.))
            .border_color(t.border)
            .child(div().flex_none().h(px(20.)).flex().items_center().child(mark))
            .child(
                div()
                    .id("heard")
                    .flex_1()
                    .min_w_0()
                    .max_h(px(110.))
                    .overflow_y_scroll()
                    .text_color(if hearing.text.is_empty() { t.muted } else { t.fg })
                    .child(text),
            )
            .child(
                button("drop-heard", "Discard", Kind::Ghost, cx).on_click(cx.listener(|this, _, _, cx| {
                    this.forget(cx);
                })),
            )
    }

    pub(super) fn read_button(&self, item: u64, text: String, cx: &Context<Self>) -> Stateful<Div> {
        let on = self.reading.as_ref().is_some_and(|r| r.item == item);
        let (glyph, name) = if on {
            (Icon::Stop, "Stop reading")
        } else {
            (Icon::Speaker, "Read aloud")
        };
        icon_button(("read", item), glyph, name, cx)
            .size(px(24.))
            .on_click(cx.listener(move |this, _, window, cx| this.read_out(item, &text, window, cx)))
    }

    pub(super) fn player(&self, cx: &Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let reading = self.reading.as_ref()?;
        let (glyph, name) = if reading.paused {
            (Icon::Play, "Go on")
        } else {
            (Icon::Pause, "Pause")
        };
        let hold = icon_button("hold-reading", glyph, name, cx).on_click(cx.listener(|this, _, _, cx| {
            if let Some(reading) = &mut this.reading {
                reading.paused = !reading.paused;
                reading.helper.order(if reading.paused { "pause" } else { "resume" });
            }
            cx.notify();
        }));
        let pace = self.own.pace;
        let faster = PACES.into_iter().find(|p| *p > pace + 0.01).unwrap_or(PACES[0]);
        let speed = button("pace", format!("{pace}×"), Kind::Ghost, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.set_pace(faster, cx)));
        let stop =
            icon_button("stop-reading", Icon::Close, "Stop reading", cx).on_click(cx.listener(|this, _, _, cx| {
                this.hush(cx);
            }));
        let bar = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(4.))
            .rounded(px(12.))
            .border_1()
            .border_color(t.border)
            .bg(t.card)
            .child(icon(Icon::Speaker, 14., t.muted))
            .child(hold)
            .child(div().flex_1().child(meter(reading.done, t.primary, cx)))
            .child(speed)
            .child(
                icon_button("along", Icon::Target, "Back to the word being read", cx)
                    .on_click(cx.listener(|this, _, _, cx| this.tell_all(News::Along, cx))),
            )
            .child(stop);
        Some(bar)
    }
}
