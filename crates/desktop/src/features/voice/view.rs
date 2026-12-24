use gpui::prelude::*;
use gpui::{Context, Div, SharedString, Stateful, div, px};
use shed_ui_kit::{
    Icon, Kind, Side, Theme, alpha, button, dots, icon, icon_button, item, menu, meter, popover, segment, switch,
};

use super::{PACES, Stage, Voice};
use crate::base::look::{card, line};
use crate::base::part::Asks;

impl Voice {
    pub(super) fn mic_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let t = Theme::of(cx);
        if !self.own.dictation {
            return None;
        }
        let on = self.hearing.is_some();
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

    pub(super) fn hearing_view(&self, cx: &Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let hearing = self.hearing.as_ref()?;
        let text = match (hearing.stage, hearing.text.is_empty()) {
            (_, false) => hearing.text.clone(),
            (Stage::Starting, true) => "Starting the microphone".into(),
            (Stage::Loading, true) => "Getting the speech model; this happens once".into(),
            (Stage::Listening, true) => "Listening".into(),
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
        let bar = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .py(px(10.))
            .border_b_1()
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
            );
        Some(bar)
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
                this.reading = None;
                cx.notify();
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
            .child(stop);
        Some(bar)
    }

    fn language_picker(&self, cx: &Context<Self>) -> Div {
        let now = &self.own.language;
        let known = &self.languages;
        let own = "The system's language".to_owned();
        let label = known
            .iter()
            .find(|l| l.id == *now)
            .map_or(own.clone(), |l| l.name.clone());
        let trigger = button("language", label, Kind::Outline, cx)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("language", cx)));
        let open = self.menu("language", cx);
        let body = open.then(|| {
            let first = (String::new(), own);
            let all = std::iter::once(first).chain(known.iter().map(|l| (l.id.clone(), l.name.clone())));
            let rows = all.map(|(id, name)| {
                item(format!("language-{id}"), None, name, id == *now, cx).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.no_menu(cx);
                        let id = id.clone();
                        this.set(|own| own.language = id, cx);
                    },
                ))
            });
            let list = div()
                .id("languages")
                .flex()
                .flex_col()
                .max_h(px(360.))
                .overflow_y_scroll()
                .children(rows);
            let close = self.closer("language");
            popover("language-menu", Side::BelowRight, menu(260., cx).child(list), close, cx)
        });
        div().relative().flex_none().child(trigger).children(body)
    }

    pub(super) fn page(&self, cx: &Context<Self>) -> Div {
        let on = self.own.dictation;
        let mic = switch("dictation", "Dictation", on, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.set(|own| own.dictation = !on, cx)));
        let pace = |p: f32| {
            let id = SharedString::from(format!("pace-{p}"));
            segment(id, format!("{p}×"), (self.own.pace - p).abs() < 0.01, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.set_pace(p, cx)))
        };
        let paces = div().flex().gap(px(2.)).children(PACES.map(pace));
        let language = self.language_picker(cx);
        let t = Theme::of(cx);
        div()
            .child(
                div()
                    .pb(px(12.))
                    .text_color(t.muted)
                    .child("Speech stays on this Mac. The first use of a language gets its model once."),
            )
            .child(
                card(cx)
                    .child(line(
                        "Dictation",
                        "Speak a prompt with the microphone button or its shortcut. Nothing is sent until you send it.",
                        mic,
                        cx,
                    ))
                    .child(line("Language", "What you speak.", language, cx))
                    .child(line("Reading speed", "For messages that are read aloud.", paces, cx).border_b_0()),
            )
    }
}
