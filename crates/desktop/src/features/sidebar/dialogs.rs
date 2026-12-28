use gpui::prelude::*;
use gpui::{ClickEvent, Context, Entity, Window, div, px};
use shed_ui_core::{Thread, ThreadCall};
use shed_ui_kit::{Kind, Theme, button, switch};

use crate::base::here::{Here, Wish};
use crate::base::look::{cancel, feet, titled};
use crate::base::part::{Asks, cover};

/// Deleting a thread, and its worktree when asked.
pub struct Delete {
    here: Entity<Here>,
    thread: Thread,
    drop_tree: bool,
}

impl Asks for Delete {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Delete {
    pub(crate) fn cover(here: &Entity<Here>, thread: Thread, cx: &mut gpui::App) {
        let view = cx.new(|_| Self {
            here: here.clone(),
            thread,
            drop_tree: false,
        });
        cover(here, 440., &view, None, cx);
    }

    fn done(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let command = ThreadCall::Delete {
            thread: self.thread.id.clone(),
            remove_worktree: self.drop_tree,
        };
        self.wish(Wish::Dismiss, cx);
        self.tell(command, window, cx);
    }
}

impl Render for Delete {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let thread = &self.thread;
        let remove = self.drop_tree;
        titled("Delete thread", &self.here, cx)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .px(px(18.))
                    .child(format!(
                        "“{}” and its history will be removed. This cannot be undone.",
                        thread.title
                    ))
                    .when(thread.worktree, |s| {
                        s.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(switch("drop-tree", "Also delete its worktree", remove, cx).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.drop_tree = !this.drop_tree;
                                        cx.notify();
                                    }),
                                ))
                                .child(div().flex_1().child("Also delete its worktree")),
                        )
                        .when(remove, |s| {
                            s.child(
                                div()
                                    .text_color(t.bad)
                                    .child("Work in it that is not committed will be lost. The branch stays."),
                            )
                        })
                    }),
            )
            .child(
                feet()
                    .child(cancel(&self.here, cx))
                    .child(button("delete-ok", "Delete", Kind::Danger, cx).on_click(cx.listener(Self::done))),
            )
    }
}
