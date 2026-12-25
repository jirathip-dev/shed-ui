use gpui::prelude::*;
use gpui::{App, Context, FontWeight, Window, div, px};
use shed_ui_core::Project;
use shed_ui_kit::{Icon, Kind, Theme, alpha, button, icon, icon_button};

use super::Composer;
use crate::base::asks::approval;
use crate::base::here::News;
use crate::base::keys::Save;
use crate::base::look::COLUMN;
use crate::base::part::{Asks, Slot, fill};

impl Composer {
    pub(super) fn project(&self, cx: &gpui::App) -> Option<Project> {
        let here = self.here.read(cx);
        here.project(&here.place()?).cloned()
    }

    pub(super) fn draft(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let area = self.area(window, cx);
        let project = self.project(cx);
        let none = self.here.read(cx).snap.newest().is_none();
        let title = project.as_ref().map_or_else(
            || "What should we do?".into(),
            |p| format!("What should we do in {}?", p.name),
        );
        let alone = "This thread gets a new folder of its own, which you can turn into a project later.";
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(12.))
                    .child(icon(Icon::Mark, 34., t.primary))
                    .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .children(self.joins(cx))
                    .when(project.is_none(), |s| s.child(div().text_color(t.muted).child(alone)))
                    .when(none, |s| {
                        s.child(
                            button("first-project", "Add project", Kind::Outline, cx)
                                .on_click(cx.listener(|this, _, _, cx| this.tell_all(News::AddProject, cx))),
                        )
                    }),
            )
            .child(area)
    }

    fn joins(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let group = self.joining.as_ref()?;
        let leave = icon_button("leave-group", Icon::Close, "Start in no group", cx).size(px(20.));
        let row = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_color(Theme::of(cx).muted)
            .child(format!("In the group {group}"))
            .child(leave.on_click(cx.listener(|this, _, _, cx| {
                this.joining = None;
                cx.notify();
            })));
        Some(row)
    }

    fn failure(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let t = Theme::of(cx);
        let why = self.here.read(cx).open.as_ref()?.thread.error.clone()?;
        Some(
            div()
                .flex()
                .gap(px(8.))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(10.))
                .bg(alpha(t.bad, 0.09))
                .text_color(t.bad)
                .child(icon(Icon::Alert, 15., t.bad))
                .child(div().flex_1().min_w_0().child(why)),
        )
    }

    pub(super) fn area(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let above = fill(&self.here, &Slot::AbovePrompt, window, cx);
        let gone = self
            .here
            .read(cx)
            .open
            .as_ref()
            .is_some_and(|o| o.thread.moved.is_some());
        let card = (!gone).then(|| self.card(window, cx));
        let column = div()
            .mx_auto()
            .w_full()
            .max_w(px(COLUMN + 24.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(self.failure(cx))
            .children(self.queue(cx))
            .children(
                self.here
                    .read(cx)
                    .open
                    .as_ref()
                    .and_then(|o| Some(approval(&o.thread.id, o.approval.as_ref()?, cx))),
            )
            .children(above)
            .children(self.secret_bar(cx))
            .children(card);
        div().flex_none().w_full().px(px(12.)).pb(px(14.)).child(column)
    }

    fn send_button(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let (busy, paused) = (self.busy(cx), self.paused(cx));
        let empty = self.field.read(cx).text().trim().is_empty()
            && self.attached.is_empty()
            && self.here.read(cx).heard.is_none();
        let (glyph, name, bg, fg) = match (busy, empty) {
            (true, true) => (Icon::Stop, "Stop (⌘.)", alpha(t.bad, 0.16), t.bad),
            (false, true) if paused => (Icon::Play, "Go on with what waits", t.primary, t.on_primary),
            (false, true) => (Icon::Up, "Send", t.active, t.faint),
            (true, false) if self.steers(false) => (Icon::Up, "Send now (⌘↩ to queue)", t.primary, t.on_primary),
            (true, false) => (Icon::Up, "Send after this turn (⌘↩ for now)", t.primary, t.on_primary),
            (false, false) => (Icon::Up, "Send", t.primary, t.on_primary),
        };
        div()
            .id("send")
            .role(gpui::accesskit::Role::Button)
            .aria_label(name)
            .tooltip(shed_ui_kit::tip(name))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(30.))
            .rounded_full()
            .bg(bg)
            .cursor_pointer()
            .hover(|s| s.opacity(0.85))
            .child(icon(glyph, 16., fg))
            .on_click(cx.listener(move |this, _, window, cx| {
                if busy && empty {
                    this.stop(window, cx);
                } else if paused && empty {
                    this.resume(window, cx);
                } else {
                    this.submit(window, cx);
                }
            }))
    }

    fn card(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let top = fill(&self.here, &Slot::PromptTop, window, cx);
        let tools = fill(&self.here, &Slot::PromptTool, window, cx);
        div()
            .on_action(cx.listener(|this, _: &Save, window, cx| this.stash(window, cx)))
            .relative()
            .flex()
            .flex_col()
            .rounded(px(18.))
            .border_1()
            .border_color(t.input)
            .bg(t.card)
            .shadow_sm()
            .children(self.offers(cx))
            .children(top)
            .children(self.attached_view(cx))
            .child(
                div()
                    .px(px(16.))
                    .pt(px(13.))
                    .pb(px(6.))
                    .min_h(px(58.))
                    .text_size(px(14.))
                    .line_height(px(21.))
                    .child(self.field.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(2.))
                    .px(px(8.))
                    .pb(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                icon_button("attach", Icon::Clip, "Attach files (⇧⌘A)", cx)
                                    .on_click(cx.listener(|this, _, window, cx| this.pick_files(window, cx))),
                            )
                            .children(self.stash_button(cx))
                            .children(self.pickers(cx)),
                    )
                    .children(tools)
                    .child(self.send_button(cx)),
            )
    }
}
