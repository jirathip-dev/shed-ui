use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, Window, div, px};
use shed_ui_core::Thread;
use shed_ui_kit::{Icon, Relief, Theme, icon};

use crate::base::here::{Here, News, Wish};

const TALK: &str = "talk";

/// Threads that are being dragged, to another place in the list or into a message.
#[derive(Clone)]
pub struct Carried {
    pub threads: Vec<Thread>,
    /// The group they are carried as.
    pub group: Option<String>,
}

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let title = match (&self.group, self.threads.as_slice()) {
            (Some(group), _) => group.clone(),
            (None, [one]) => one.title.clone(),
            (None, all) => format!("{} threads", all.len()),
        };
        div()
            .flex()
            .items_center()
            .gap(px(7.))
            .max_w(px(240.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(9.))
            .raised(cx)
            .text_color(t.fg)
            .text_size(px(13.))
            .shadow(t.drop(40.))
            .child(icon(Icon::Chat, 13., t.muted))
            .child(div().min_w_0().truncate().child(title))
    }
}

/// Take threads that are dropped anywhere on `talk` into its message.
pub fn takes(talk: Div, here: &Entity<Here>) -> Div {
    let here = here.clone();
    talk.group(TALK).on_drop(move |carried: &Carried, _, cx| {
        let news = News::Use(carried.threads.clone());
        here.update(cx, |_, cx| cx.emit(Wish::Tell(news)));
    })
}

/// Shows on the message field, while threads are over its conversation, that they would go in there.
pub fn target(round: f32, cx: &App) -> Div {
    let t = Theme::of(cx);
    let words = div()
        .px(px(10.))
        .py(px(4.))
        .rounded(px(9.))
        .raised(cx)
        .text_size(px(12.))
        .text_color(t.info)
        .child("Use in this message");
    div()
        .absolute()
        .inset_0()
        .rounded(px(round))
        .border_2()
        .border_dashed()
        .border_color(t.info)
        .invisible()
        .group_drag_over::<Carried>(TALK, gpui::Styled::visible)
        .child(
            div()
                .absolute()
                .top(px(-36.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(words),
        )
}
