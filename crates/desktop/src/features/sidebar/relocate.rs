use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, px};
use shed_ui_core::{Thread, ThreadCall};
use shed_ui_kit::{Icon, Theme, item};

use crate::base::here::{Here, Wish};
use crate::base::look::{cancel, feet, titled};
use crate::base::part::{Asks, cover};

/// Choosing where a thread goes on.
pub struct Relocate {
    here: Entity<Here>,
    thread: Thread,
}

impl Asks for Relocate {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Relocate {
    pub(crate) fn cover(here: &Entity<Here>, thread: Thread, cx: &mut gpui::App) {
        let here = here.clone();
        let view = cx.new(|_| Self {
            here: here.clone(),
            thread,
        });
        cover(&here, 420., &view, None, cx);
    }

    fn done(&self, project: Option<String>, window: &Window, cx: &mut Context<Self>) {
        let thread = self.thread.id.clone();
        self.tell(ThreadCall::Relocate { thread, project }, window, cx);
        self.wish(Wish::Dismiss, cx);
    }
}

impl Render for Relocate {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = &self.here.read(cx).snap;
        let known = snap
            .choices()
            .filter(|p| p.path != self.thread.cwd)
            .map(|p| (Some(p.id.clone()), Icon::Folder, p.name.clone()));
        let alone = (None, Icon::Chat, "A new folder, without a project".to_owned());
        let rows = known.chain([alone]).enumerate().map(|(i, (project, glyph, name))| {
            item(("relocate", i), Some(glyph), name, false, cx)
                .on_click(cx.listener(move |this, _, window, cx| this.done(project.clone(), window, cx)))
        });
        let about = "The conversation goes along and the next message works there. The files stay where they are.";
        let list = div()
            .id("homes")
            .flex()
            .flex_col()
            .max_h(px(300.))
            .overflow_y_scroll()
            .px(px(10.))
            .children(rows);
        titled("Move thread", &self.here, cx)
            .child(
                div()
                    .px(px(18.))
                    .pb(px(10.))
                    .text_color(Theme::of(cx).muted)
                    .child(about),
            )
            .child(list)
            .child(feet().child(cancel(&self.here, cx)))
    }
}
