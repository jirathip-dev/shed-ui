use std::ops::Range;

use gpui::prelude::*;
use gpui::{Context, Div, Window, div, px};
use serde::{Deserialize, Serialize};
use shed_ui_core::mention::thread_links;
use shed_ui_core::rich;
use shed_ui_core::timeline::Noise;
use shed_ui_kit::{Change, Chip, Ink, Manner, Press, Touch, segment, switch};

use super::follow::Follow;
use super::{Composer, ID, Own};
use crate::base::look::{card, line};
use crate::base::part::Asks;
use crate::base::stash::stash_moved;

/// Which key sends the prompt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sends {
    #[default]
    Enter,
    Lines,
    Command,
}

impl Sends {
    fn breaks(self, text: &str) -> bool {
        match self {
            Self::Enter => false,
            Self::Lines => text.contains('\n'),
            Self::Command => true,
        }
    }
}

const fn ink(ink: rich::Ink) -> Ink {
    match ink {
        rich::Ink::Heading(level) => Ink::Heading(level),
        rich::Ink::Strong => Ink::Strong,
        rich::Ink::Slant => Ink::Slant,
        rich::Ink::Struck => Ink::Struck,
        rich::Ink::Code => Ink::Code,
        rich::Ink::Quote => Ink::Quote,
        rich::Ink::Link => Ink::Link,
        rich::Ink::Sign => Ink::Sign,
    }
}

fn dress(text: &str) -> Vec<Touch> {
    let touch = |t: rich::Touch| Touch {
        range: t.range,
        ink: ink(t.ink),
        within: t.within,
    };
    rich::touches(text).into_iter().map(touch).collect()
}

pub(super) fn chips(text: &str) -> Vec<Chip> {
    let links = thread_links(text).into_iter();
    links.map(|(range, name)| Chip { range, name }).collect()
}

fn press(text: &str, select: &Range<usize>, press: Press) -> Option<Change> {
    let press = match press {
        Press::Enter => rich::Press::Enter,
        Press::Line => rich::Press::Line,
        Press::In => rich::Press::In,
        Press::Out => rich::Press::Out,
        Press::Type(sign) => rich::Press::Type(sign),
    };
    rich::press(text, select, press).map(|c| Change {
        range: c.range,
        text: c.text,
        select: c.select,
    })
}

impl Own {
    fn let_go(&mut self, moved: bool) {
        if moved {
            self.unmoved.clear();
        }
    }
}

impl Composer {
    pub(super) fn wear(&self, cx: &mut Context<Self>) {
        let manner = (!self.own.plain).then_some(Manner { dress, press });
        self.field.update(cx, |c, cx| c.wear(manner, cx));
    }

    pub(super) fn breaks(&self, cx: &mut Context<Self>) -> bool {
        self.field.update(cx, |c, cx| {
            let breaks = self.own.sends.breaks(c.text());
            if breaks {
                c.break_line(cx);
            }
            breaks
        })
    }

    pub(super) fn command_enter(&mut self, window: &Window, cx: &mut Context<Self>) {
        let other = !self.own.sends.breaks(self.field.read(cx).text());
        self.send_other(other, window, cx);
    }

    fn set(&mut self, change: impl FnOnce(&mut Own), cx: &mut Context<Self>) {
        self.own_now(cx);
        change(&mut self.own);
        self.own.let_go(stash_moved(cx));
        self.remember(ID, &self.own, cx);
        self.wear(cx);
    }

    pub(super) fn settings(&self, cx: &Context<Self>) -> Div {
        let row = || div().flex().gap(px(2.));
        let follow = |id: &'static str, label: &'static str, follow| {
            segment(id, label, self.own.follow == follow, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.set(|own| own.follow = follow, cx)))
        };
        let sends = |id: &'static str, label: &'static str, sends| {
            segment(id, label, self.own.sends == sends, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.set(|own| own.sends = sends, cx)))
        };
        let noise = |id: &'static str, label: &'static str, noise| {
            segment(id, label, self.here.read(cx).prefs.noise == noise, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.set_prefs(|p| p.noise = noise, cx)))
        };
        let plain = self.own.plain;
        let rich = switch("rich", "Style Markdown while typing", !plain, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.set(|own| own.plain = !plain, cx)));
        card(cx)
            .child(line(
                "Messages while the agent works",
                "Steer adds them to the running turn, if the agent takes them. Queue holds them for the next turn. ⌘↩ does the opposite.",
                row()
                    .child(follow("follow-steer", "Steer", Follow::Steer))
                    .child(follow("follow-queue", "Queue", Follow::Queue)),
                cx,
            ))
            .child(line(
                "Send with",
                "Where ⌘↩ sends, ↩ starts a new line. “⌘↩ for long” asks for it once the message has several lines.",
                row()
                    .child(sends("send-enter", "↩", Sends::Enter))
                    .child(sends("send-lines", "⌘↩ for long", Sends::Lines))
                    .child(sends("send-command", "⌘↩", Sends::Command)),
                cx,
            ))
            .child(line(
                "Tool calls in chat",
                "“Failed” shows a call while it runs and keeps it when it did not work. “Zen” shows only what you wrote and the final replies. Questions and errors always show.",
                row()
                    .child(noise("noise-all", "All", Noise::All))
                    .child(noise("noise-failed", "Failed", Noise::Failed))
                    .child(noise("noise-quiet", "None", Noise::Quiet))
                    .child(noise("noise-zen", "Zen", Noise::Zen)),
                cx,
            ))
            .child(
                line(
                    "Style Markdown while typing",
                    "Lists and quotes also go on by themselves with ⇧↩ and move with ⇥, and signs typed over selected words go around them. The agent gets the text as you typed it.",
                    rich,
                    cx,
                )
                .border_b_0(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Own, Sends};

    #[test]
    fn the_settings_hold_the_old_stash_until_it_has_its_own_file() {
        let old = r#"{"plain":false,"stash":[{"text":"Put aside before the update"}]}"#;
        let saved = |moved: bool| {
            let mut own: Own = serde_json::from_str(old).unwrap();
            own.plain = true;
            own.let_go(moved);
            serde_json::to_string(&own).unwrap()
        };
        assert!(saved(false).contains("Put aside before the update"));
        assert!(!saved(true).contains("stash"));
        assert!(saved(true).contains(r#""plain":true"#));
    }

    #[test]
    fn return_breaks_the_line_where_command_return_sends() {
        let breaks = |sends: Sends| ["a", "a\nb"].map(|text| sends.breaks(text));
        assert_eq!(breaks(Sends::Enter), [false, false]);
        assert_eq!(breaks(Sends::Lines), [false, true]);
        assert_eq!(breaks(Sends::Command), [true, true]);
    }
}
