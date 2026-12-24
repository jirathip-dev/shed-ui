use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, SharedString, div, px};
use shed_ui_core::{Access, Named, fmt};
use shed_ui_kit::{Icon, Side, Theme, icon, popover};

use super::Composer;
use crate::base::part::Asks;

fn model_name(models: &[Named], id: Option<&String>) -> String {
    let Some(id) = id else { return "Default model".into() };
    models
        .iter()
        .find(|m| m.id == *id)
        .map_or_else(|| id.clone(), |m| m.name.clone())
}

impl Composer {
    fn picker(
        &self,
        id: &'static str,
        glyph: Option<Icon>,
        label: impl Into<SharedString>,
        which: &'static str,
        body: impl FnOnce(&Context<Self>) -> Div,
        cx: &Context<Self>,
    ) -> AnyElement {
        let t = Theme::of(cx);
        let open = self.menu(which, cx);
        let trigger = div()
            .id(id)
            .role(gpui::accesskit::Role::Button)
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(28.))
            .px(px(8.))
            .max_w(px(220.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(12.5))
            .text_color(t.muted)
            .hover(move |s| s.bg(t.hover).text_color(t.fg))
            .when(open, move |s| s.bg(t.active))
            .children(glyph.map(|g| icon(g, 14., t.muted)))
            .child(div().min_w_0().truncate().child(label.into()))
            .child(icon(Icon::Down, 11., t.faint))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(which, cx)));
        let body = open.then(|| {
            let body = body(cx);
            popover(id, Side::AboveLeft, body, self.closer(which), cx)
        });
        div()
            .relative()
            .flex_none()
            .child(trigger)
            .children(body)
            .into_any_element()
    }

    fn project_picker(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.here.read(cx).open.is_some() {
            return None;
        }
        let label = self.project(cx).map_or_else(|| "Project".to_owned(), |p| p.name);
        Some(self.picker(
            "pick-project",
            Some(Icon::Folder),
            label,
            "project",
            |cx| self.project_menu(cx),
            cx,
        ))
    }

    fn access_picker(&self, access: Access, cx: &Context<Self>) -> AnyElement {
        let (glyph, label) = match access {
            Access::Ask => (Icon::Lock, "Ask first"),
            Access::Full => (Icon::Unlock, "Full access"),
        };
        self.picker(
            "pick-access",
            Some(glyph),
            label,
            "access",
            |cx| Self::access_menu(access, cx),
            cx,
        )
    }

    fn where_picker(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.here.read(cx).open.is_some() || self.branches.is_empty() {
            return None;
        }
        let label = match (self.here.read(cx).choice.worktree, &self.base) {
            (false, _) => "Current checkout".to_owned(),
            (true, None) => "New worktree".to_owned(),
            (true, Some(b)) => format!("Worktree from {b}"),
        };
        let glyph = if self.here.read(cx).choice.worktree {
            Icon::Tree
        } else {
            Icon::Branch
        };
        Some(self.picker("pick-where", Some(glyph), label, "where", |cx| self.where_menu(cx), cx))
    }

    pub(super) fn pickers(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let here = self.here.read(cx);
        let thread = here.open.as_ref().map(|o| &o.thread);
        let agent = thread
            .map(|x| x.agent.clone())
            .or_else(|| here.choice.agent.clone())
            .unwrap_or_default();
        let known = here
            .snap
            .agents
            .iter()
            .find(|a| a.id == agent)
            .cloned()
            .unwrap_or_default();
        let (model, effort, access) = match thread {
            Some(x) => (x.model.as_ref(), x.effort.clone(), x.access),
            None => (
                here.choice.model.as_ref(),
                here.choice.effort.clone(),
                here.choice.access,
            ),
        };
        let name = fmt::agent_name(&agent);
        let label = if agent.is_empty() {
            "No agent installed".into()
        } else {
            format!("{name} · {}", model_name(&known.models, model))
        };
        let mut out = Vec::new();
        out.extend(self.project_picker(cx));
        out.push(self.picker(
            "pick-model",
            Some(Icon::Spark),
            label,
            "model",
            |cx| self.model_menu(cx),
            cx,
        ));
        if !known.efforts.is_empty() {
            let label = effort
                .clone()
                .filter(|e| e != "default")
                .unwrap_or_else(|| "Default effort".into());
            let menu = |cx: &Context<Self>| Self::effort_menu(&known.efforts, effort.as_ref(), cx);
            out.push(self.picker("pick-effort", None, label, "effort", menu, cx));
        }
        out.push(self.access_picker(access, cx));
        if let Some(open) = self.here.read(cx).open.as_ref().filter(|o| o.modes.len() > 1) {
            let label = open
                .modes
                .iter()
                .find(|m| Some(&m.id) == open.mode.as_ref())
                .map_or("Mode".into(), |m| m.name.clone());
            out.push(self.picker("pick-mode", None, label, "mode", |cx| self.mode_menu(cx), cx));
        }
        out.extend(self.where_picker(cx));
        out
    }
}
