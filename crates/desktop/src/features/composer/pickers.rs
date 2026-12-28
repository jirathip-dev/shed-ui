use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, div, px};
use shed_ui_kit::{Icon, Side, Theme, icon, popover};

use super::Composer;
use crate::base::part::Asks;

impl Composer {
    pub(super) fn copies(&self, cx: &gpui::App) -> bool {
        self.here.read(cx).choice.worktree || !self.also.is_empty()
    }

    pub(super) fn picker(
        &self,
        id: &'static str,
        glyph: Icon,
        label: impl Into<SharedString>,
        (which, side): (&'static str, Side),
        body: impl FnOnce(&Context<Self>) -> Div,
        cx: &Context<Self>,
    ) -> AnyElement {
        let t = Theme::of(cx);
        let open = self.menu(which, cx);
        let label = label.into();
        let trigger = div()
            .id(id)
            .role(gpui::accesskit::Role::Button)
            .aria_label(label.clone())
            .tab_index(0)
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(28.))
            .px(px(8.))
            .max_w(px(260.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(12.5))
            .text_color(t.muted)
            .hover(move |s| s.bg(t.hover).text_color(t.fg))
            .focus_visible(move |s| s.bg(t.active))
            .when(open, move |s| s.bg(t.active))
            .child(icon(glyph, 14., t.muted))
            .child(div().min_w_0().truncate().child(label))
            .child(icon(Icon::Down, 11., t.faint))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(which, cx)));
        let body = open.then(|| popover(id, side, body(cx), self.closer(which), cx));
        div()
            .relative()
            .flex_none()
            .child(trigger)
            .children(body)
            .into_any_element()
    }

    pub(super) fn project_picker(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let project = self.project(cx);
        let none = project.is_none();
        let name = project.map_or_else(|| "No project".to_owned(), |p| p.name);
        let trigger = div()
            .id("pick-project")
            .role(gpui::accesskit::Role::Button)
            .aria_label(format!("Project, {name}"))
            .tab_index(0)
            .px(px(3.))
            .border_b_1()
            .border_color(t.faint)
            .cursor_pointer()
            .hover(move |s| s.border_color(t.fg))
            .focus_visible(move |s| s.border_color(t.info))
            .when(none, |s| s.text_color(t.muted))
            .when(!none, |s| {
                s.text_size(px(24.))
                    .line_height(px(32.))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .child(name)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu("project", cx)));
        let body = self.menu("project", cx).then(|| {
            let body = self.project_menu(cx);
            popover("pick-project", Side::BelowLeft, body, self.closer("project"), cx)
        });
        div().relative().flex_none().child(trigger).children(body)
    }

    pub(super) fn copy_row(&self, cx: &Context<Self>) -> Option<Div> {
        if self.here.read(cx).open.is_some() || self.branches.is_empty() {
            return None;
        }
        let copies = self.copies(cx);
        let (glyph, label) = if copies {
            (Icon::Copy, "Its own copy")
        } else {
            (Icon::Folder, "The project's folder")
        };
        let place = self.picker(
            "pick-where",
            glyph,
            label,
            ("where", Side::AboveLeft),
            |cx| self.where_menu(cx),
            cx,
        );
        let from = copies.then(|| {
            let label = self.base.clone().unwrap_or_else(|| "Current commit".into());
            let at = ("base", Side::AboveLeft);
            self.picker("pick-base", Icon::Branch, label, at, |cx| self.base_menu(cx), cx)
        });
        let row = div().flex().flex_wrap().gap(px(4.)).px(px(8.)).child(place);
        Some(row.children(from).children(self.repo_picker(cx)))
    }
}
