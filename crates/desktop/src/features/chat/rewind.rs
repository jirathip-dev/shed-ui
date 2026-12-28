use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, px};
use shed_ui_core::fmt::upload_name;
use shed_ui_core::timeline::Row;
use shed_ui_core::{GitCall, Reply};
use shed_ui_kit::{Kind, Theme, button};

use super::Chat;
use crate::base::here::{Here, Wish};
use crate::base::look::{cancel, feet, titled};
use crate::base::part::{Asks, cover};
use crate::base::returned::{Back, give_back};

/// The question before going back to an earlier message.
pub struct Rewind {
    here: Entity<Here>,
    chat: Entity<Chat>,
    item: u64,
}

impl Rewind {
    pub(crate) fn cover(here: &Entity<Here>, chat: Entity<Chat>, item: u64, cx: &mut gpui::App) {
        let view = cx.new(|_| Self {
            here: here.clone(),
            chat,
            item,
        });
        cover(here, 440., &view, None, cx);
    }
}

impl Render for Rewind {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let repo = self.here.read(cx).git.as_ref().is_some_and(|g| g.repo);
        let go = |forget| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
                let item = this.item;
                this.chat.update(cx, |chat, cx| chat.go_back(item, forget, window, cx));
            })
        };
        let (files, both) = (go(false), go(true));
        let about = if repo {
            "Every file in this thread's folder returns to how it was before this message, also what you changed \
             yourself since. The conversation can go back too: the agent forgets it from here on, and the message \
             waits in the prompt."
        } else {
            "The conversation from here on is dropped and the agent forgets it. This folder is not a git repository, \
             so its files stay as they are."
        };
        titled("Go back to before this message?", &self.here, cx)
            .child(div().px(px(18.)).text_color(Theme::of(cx).muted).child(about))
            .child(
                feet()
                    .child(cancel(&self.here, cx))
                    .when(repo, |s| {
                        s.child(button("rewind-files", "Files only", Kind::Outline, cx).on_click(files))
                    })
                    .child(
                        button(
                            "rewind-ok",
                            if repo { "Files and conversation" } else { "Go back" },
                            Kind::Danger,
                            cx,
                        )
                        .on_click(both),
                    ),
            )
    }
}

impl Chat {
    pub(super) fn go_back(&self, item: u64, forget: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread_id(cx) else {
            return;
        };
        self.wish(Wish::Dismiss, cx);
        let said = self.rows.iter().find_map(|row| match row {
            Row::User { id, text, files, .. } if *id == item => Some((text.clone(), files.clone())),
            _ => None,
        });
        let command = GitCall::Rewind {
            thread: thread.clone(),
            item,
            forget,
        };
        let back = move |cx: &mut gpui::App| {
            if let Some((text, files)) = said.filter(|_| forget) {
                let named = files.into_iter().map(|file| (upload_name(&file).to_owned(), file));
                let back = Back {
                    thread: Some(thread),
                    text,
                    files: named.collect(),
                    ..Back::default()
                };
                give_back(back, cx);
            }
        };
        let gone = back.clone();
        let then = move |this: &mut Self, result, _: &mut Window, cx: &mut Context<Self>| match result {
            Ok(reply) => {
                if let Reply::Git { git } = reply {
                    this.here.update(cx, |here, _| here.git = Some(git));
                }
                this.wish(Wish::Again, cx);
                let what = if forget {
                    "The conversation is back to before that message"
                } else {
                    "The files are back to how they were"
                };
                this.notice(what, false, cx);
                back(cx);
            }
            Err(why) => this.notice(why, true, cx),
        };
        self.ask_safely(command, window, cx, then, move |result, cx| {
            if result.is_ok() {
                gone(cx);
            }
        });
    }
}
