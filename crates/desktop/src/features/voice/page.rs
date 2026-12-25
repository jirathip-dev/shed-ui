use gpui::prelude::*;
use gpui::{Context, Div, SharedString, Stateful, div, px};
use shed_ui_kit::{Icon, Kind, Side, Theme, button, icon, item, menu, popover, segment, switch};

use super::said::Named;
use super::{Goal, Own, PACES, Press, Voice, Way};
use crate::base::look::{card, line};
use crate::base::part::Asks;

const SPEECH: &str = "speech";

impl Voice {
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

    fn microphone_picker(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let there = |m: &Named| self.connected.iter().any(|c| c.id == m.id);
        let picked = &self.own.microphones;
        let used = picked.iter().find(|m| there(m));
        let label = used.map_or_else(|| "The system's choice".into(), |m| m.name.clone());
        let trigger = button("microphone", label, Kind::Outline, cx)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("microphone", cx)));
        let body = self.menu("microphone", cx).then(|| {
            let new = self.connected.iter().filter(|c| picked.iter().all(|m| m.id != c.id));
            let rows = picked.iter().chain(new).enumerate().map(|(n, m)| {
                let on = used.is_some_and(|u| u.id == m.id);
                let away = (!there(m)).then(|| div().flex_none().text_color(t.faint).child("not connected"));
                let wanted = m.clone();
                item(("microphone", n), None, m.name.clone(), on, cx)
                    .children(away)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.no_menu(cx);
                        let wanted = wanted.clone();
                        this.set(|own| own.prefer(wanted), cx);
                    }))
            });
            let own = item("microphone-own", None, "The system's choice", used.is_none(), cx).on_click(cx.listener(
                |this, _, _, cx| {
                    this.no_menu(cx);
                    this.set(|own| own.microphones.clear(), cx);
                },
            ));
            let close = self.closer("microphone");
            let list = menu(280., cx).child(own).children(rows);
            popover("microphone-menu", Side::BelowRight, list, close, cx)
        });
        div().relative().flex_none().child(trigger).children(body)
    }

    fn choices<T: Copy + PartialEq + 'static, const N: usize>(
        now: T,
        all: [(&'static str, T); N],
        set: fn(&mut Own, T),
        cx: &Context<Self>,
    ) -> Div {
        let one = |(name, value): (&'static str, T)| {
            segment(name, name, value == now, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.set(|own| set(own, value), cx)))
        };
        div().flex().flex_none().gap(px(2.)).children(all.map(one))
    }

    fn trial(&self, cx: &Context<Self>) -> Div {
        let running = self.hearing.as_ref().filter(|h| matches!(h.goal, Goal::Trial));
        let on = running.is_some();
        let name = if on { "Stop" } else { "Try it" };
        let go = button("try-voice", name, Kind::Outline, cx).on_click(cx.listener(move |this, _, window, cx| {
            if on {
                this.stop_hearing(false);
                cx.notify();
            } else {
                this.begin(Goal::Trial, window, cx);
            }
        }));
        let shown = match (running, self.tried.as_deref()) {
            (Some(hearing), _) => Some(self.hearing_view(hearing, cx).into_any_element()),
            (None, Some(text)) if !text.is_empty() => {
                let heard = div().px(px(16.)).py(px(10.)).child(format!("Heard: {text}"));
                Some(heard.into_any_element())
            }
            _ => None,
        };
        let about = "Say something to see that the microphone and the language are right. Nothing is kept.";
        div().child(line("Test", about, go, cx).border_b_0()).children(shown)
    }

    fn more(cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        button("speech-page", "Open", Kind::Outline, cx)
            .child(icon(Icon::Right, 12., t.muted))
            .on_click(cx.listener(|this, _, _, cx| this.go(SPEECH, cx)))
    }

    fn listening(&self, cx: &Context<Self>) -> Div {
        let ways = [
            ("This Mac", Way::Near),
            ("A speech service", Way::Service),
            ("The model", Way::Sound),
        ];
        let ways = Self::choices(self.own.way, ways, |own, way| own.way = way, cx);
        let about = match self.own.way {
            Way::Near => "What you say stays on this Mac. A language gets its model once, at the first use.",
            Way::Service => "The recording goes to the service that is chosen below, and is not kept.",
            Way::Sound => {
                "The recording itself goes with the message, for models that listen. Elsewhere this Mac writes it down."
            }
        };
        let press = [("Either", Press::Auto), ("Hold", Press::Hold), ("Press", Press::Toggle)];
        let press = Self::choices(self.own.press, press, |own, press| own.press = press, cx);
        card(cx)
            .mt(px(14.))
            .child(line("Who writes it down", about, ways, cx))
            .child(line("Language", "What you speak.", self.language_picker(cx), cx))
            .child(line(
                "Microphone",
                "The one you pick goes first. When it is not connected, the one picked before it is used.",
                self.microphone_picker(cx),
                cx,
            ))
            .child(line(
                "Shortcut",
                "Hold it while you speak, or press it to start and again to stop. Either does both.",
                press,
                cx,
            ))
            .child(line(
                "Words and speech service",
                "Names to spell right, corrections, and the service. The computer you are connected to keeps them.",
                Self::more(cx),
                cx,
            ))
            .child(self.trial(cx))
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
        let about = "Speak a prompt, a comment or a note on lines, with the microphone button or the shortcut. Nothing \
                     is sent until you send it.";
        div()
            .child(
                card(cx)
                    .child(line("Dictation", about, mic, cx))
                    .child(line("Reading speed", "For messages that are read aloud.", paces, cx).border_b_0()),
            )
            .when(on, |s| s.child(self.listening(cx)))
    }
}
