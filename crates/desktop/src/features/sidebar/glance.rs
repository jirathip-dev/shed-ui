use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Hsla, div, px};
use shed_ui_core::{Pull, RepoTag, Thread};
use shed_ui_kit::{Icon, ROUND, Relief, Theme, beside, icon, rule};

use super::Sidebar;
use super::row::{pulls_menu, row_menu};
use crate::base::look::{pull_color, stand_look};
use crate::base::part::Asks;
use crate::base::text::now;

const PAUSE: Duration = Duration::from_millis(450);
const WIDE: f32 = 310.;
const LINE: f32 = 25.;
const ABOVE: f32 = 270.;

fn line(glyph: Icon, color: Hsla, text: String) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(9.))
        .py(px(3.))
        .child(div().flex_none().pt(px(2.)).child(icon(glyph, 14., color)))
        .child(div().flex_1().min_w_0().child(text))
}

fn shown(window: f32, count: usize) -> usize {
    let mut left = window - ABOVE;
    let holds = std::iter::from_fn(|| {
        left -= LINE;
        (left >= 0.).then_some(())
    });
    let holds = holds.take(count).count();
    if holds < count { holds.saturating_sub(1) } else { count }
}

fn pull_line(pull: &Pull, t: &Theme) -> Div {
    let state = pull.state.clone().unwrap_or_default();
    let color = pull_color(&state, t);
    div()
        .flex()
        .items_center()
        .gap(px(9.))
        .h(px(LINE))
        .child(icon(Icon::Pull, 14., color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(format!("{} {}", pull.name, pull.title)),
        )
        .child(div().flex_none().text_size(px(11.5)).text_color(color).child(state))
}

impl Sidebar {
    pub(super) fn hovered(&mut self, thread: &str, on: bool, cx: &mut Context<Self>) {
        if !on {
            if self.pointed.as_deref() == Some(thread) || self.pointing.as_ref().is_some_and(|(id, _)| id == thread) {
                self.unpoint(cx);
            }
            return;
        }
        let id = thread.to_owned();
        let wait = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            this.update(cx, |this, cx| {
                let Some((id, _)) = this.pointing.take() else { return };
                if !cx.has_active_drag() {
                    this.pointed = Some(id);
                    cx.notify();
                }
            })
            .ok();
        });
        self.pointing = Some((id, wait));
    }

    pub(super) fn unpoint(&mut self, cx: &mut Context<Self>) {
        self.pointing = None;
        if self.pointed.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn point_here(&mut self, cx: &mut Context<Self>) {
        let alone = self.here.read(cx).alone.is_some();
        let Some(id) = self.current(cx).filter(|_| !alone) else {
            return;
        };
        if self.pointed.as_ref() == Some(&id) {
            self.unpoint(cx);
            return;
        }
        self.reel.reveal(&format!("thread/{id}"));
        self.set_prefs(|p| p.sidebar_open = true, cx);
        self.no_menu(cx);
        (self.pointing, self.pointed) = (None, Some(id));
        cx.notify();
    }

    pub(super) fn glance(&self, thread: &Thread, repos: &[RepoTag], cx: &Context<Self>) -> Option<AnyElement> {
        let menu = self.menu(&row_menu(thread), cx) || self.menu(&pulls_menu(thread), cx);
        if self.pointed.as_ref() != Some(&thread.id) || menu {
            return None;
        }
        let t = Theme::of(cx);
        let host = &self.here.read(cx).snap.host;
        let host = thread.moved.as_ref().map_or(host, |moved| &moved.name);
        let host = thread.elsewhere.as_ref().map_or(host, |there| &there.name);
        let mut names = repos.iter().map(|r| r.name.as_str());
        let first = names.next().unwrap_or_default();
        let others: Vec<&str> = names.collect();
        let also = if others.is_empty() {
            String::new()
        } else {
            format!(", also {}", others.join(", "))
        };
        let (mark, color) = stand_look(thread.stand().0, &t);
        let glyph = if thread.worktree { Icon::Tree } else { Icon::Branch };
        let branch = thread.branch.clone().map(|branch| line(glyph, t.muted, branch));
        let pulls = thread.pulls();
        let helped = thread.helped().map(|text| line(Icon::Person, t.muted, text));
        let tall = self.tall - if helped.is_some() { LINE } else { 0. };
        let count = shown(tall, pulls.len());
        let left = pulls.len() - count;
        let shown = pulls.iter().take(count).map(|pull| pull_line(pull, &t));
        let body = div()
            .flex()
            .flex_col()
            .w(px(WIDE))
            .px(px(14.))
            .py(px(12.))
            .rounded(px(ROUND))
            .raised(cx)
            .shadow(t.drop(50.))
            .text_size(px(12.5))
            .text_color(t.muted)
            .child(
                div()
                    .pb(px(5.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg)
                    .child(thread.title.clone()),
            )
            .child(line(Icon::Machine, t.muted, format!("{first} on {host}{also}")))
            .children(branch)
            .child(line(mark, color, thread.goes(now())))
            .child(line(Icon::Spark, t.muted, thread.hands()))
            .children(helped)
            .when(!pulls.is_empty(), |s| s.child(div().py(px(7.)).child(rule(cx))))
            .children(shown)
            .when(left > 0, |s| {
                s.child(line(Icon::Pull, t.faint, format!("and {left} more")))
            });
        Some(beside(body))
    }
}

#[cfg(test)]
mod tests {
    use super::shown;

    #[test]
    fn as_many_pull_requests_show_as_fit_and_one_line_says_how_many_are_left() {
        assert_eq!([shown(820., 6), shown(820., 22), shown(820., 23)], [6, 22, 21]);
        assert_eq!([shown(480., 8), shown(480., 9), shown(480., 40)], [8, 7, 7]);
        assert_eq!(shown(100., 3), 0);
    }
}
