use gpui::prelude::*;
use gpui::{ClickEvent, Context, Entity, Focusable as _, Subscription, Window, div, px};
use shed_ui_core::{ShelfCall, Thread, ThreadCall};
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, Theme, button, item, switch};

use crate::base::here::{Here, Wish};
use crate::base::look::{boxed, cancel, feet, field, titled};
use crate::base::part::{Asks, cover};

/// Choosing the group that threads join.
pub struct Group {
    here: Entity<Here>,
    threads: Vec<String>,
    groups: Vec<String>,
    name: Entity<Field>,
    _held: Subscription,
}

impl Asks for Group {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Group {
    pub(crate) fn cover(here: &Entity<Here>, threads: Vec<String>, window: &Window, cx: &mut gpui::App) {
        let session = here.read(cx).session.clone();
        let groups = session.map_or_default(|s| s.store().groups());
        let name = field("Name of a new group", "", false, cx);
        let focus = name.focus_handle(cx);
        let view = cx.new(|cx| Self {
            here: here.clone(),
            threads,
            groups,
            _held: cx.subscribe_in(&name, window, |this: &mut Self, _, event, window, cx| match event {
                FieldEvent::Submit => this.create(window, cx),
                FieldEvent::Escape => this.wish(Wish::Dismiss, cx),
                _ => {}
            }),
            name,
        });
        cover(here, 420., &view, Some(focus), cx);
    }

    fn create(&self, window: &Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().to_owned();
        self.join(name, window, cx);
    }

    fn join(&self, group: String, window: &Window, cx: &mut Context<Self>) {
        let threads = self.threads.clone();
        let group = Some(group);
        self.tell(ShelfCall::Join { threads, group }, window, cx);
        self.wish(Wish::Dismiss, cx);
    }
}

impl Render for Group {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.groups.iter().enumerate().map(|(i, group)| {
            let name = group.clone();
            item(("join", i), Some(Icon::Folder), group.clone(), false, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.join(name.clone(), window, cx)))
        });
        let list = div()
            .id("groups")
            .flex()
            .flex_col()
            .max_h(px(240.))
            .overflow_y_scroll()
            .px(px(10.))
            .pb(px(10.))
            .children(rows);
        titled("Add to group", &self.here, cx)
            .child(list)
            .child(div().px(px(18.)).child(boxed(&self.name, cx)))
            .child(
                feet().child(cancel(&self.here, cx)).child(
                    button("group-ok", "Create group", Kind::Primary, cx)
                        .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                ),
            )
    }
}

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
                                    .text_color(t.warn)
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
