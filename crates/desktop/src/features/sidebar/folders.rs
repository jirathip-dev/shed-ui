use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, Stateful, Window, div, px};
use shed_ui_core::folders::{Folder, folders};
use shed_ui_core::{ProjectCall, Thread};
use shed_ui_kit::{Icon, Side, Theme, icon, icon_button, item, menu, popover, rule};

use super::Sidebar;
use super::shelf::{OPEN, urgency};
use crate::base::here::View;
use crate::base::look::project_badge;
use crate::base::part::Asks;

pub(super) const FOLDER: &str = "Folder";

#[derive(Clone)]
struct Moving {
    id: String,
    name: String,
}

impl Render for Moving {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .border_1()
            .border_color(t.border)
            .bg(t.popover)
            .text_color(t.fg)
            .text_size(px(13.))
            .shadow_md()
            .child(self.name.clone())
    }
}

impl Sidebar {
    pub(super) fn in_order(&self, cx: &Context<Self>) -> Vec<Thread> {
        let here = self.here.read(cx);
        let s = &here.sections;
        let mut out: Vec<Thread> = if self.own.by_project {
            let folders = folders(s, &here.snap.projects);
            let pinned = s.open.iter().filter(|t| t.pinned).cloned();
            pinned.chain(folders.into_iter().flat_map(|f| f.threads)).collect()
        } else {
            s.open.iter().chain(&s.working).cloned().collect()
        };
        out.extend(s.settled.iter().chain(&s.snoozed).cloned());
        out
    }

    pub(super) fn by_project(&mut self, cx: &mut Context<Self>) {
        self.own.by_project = !self.own.by_project;
        self.remember(super::ID, &self.own, cx);
        self.no_menu(cx);
        cx.notify();
    }

    pub(super) fn foldered(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let here = self.here.read(cx);
        let pinned: Vec<Thread> = here.sections.open.iter().filter(|t| t.pinned).cloned().collect();
        let mut out = self.shelved(OPEN, &pinned, cx);
        let all = folders(&here.sections, &here.snap.projects);
        out.extend(all.iter().map(|folder| self.folder(folder, cx)));
        out
    }

    fn folder(&self, folder: &Folder, cx: &Context<Self>) -> AnyElement {
        let key = format!("folder/{}", folder.project.as_deref().unwrap_or_default());
        let open = !self.own.turned.contains(&key);
        let here = self.here.read(cx).thread_id();
        let shown = folder.threads.iter().filter(|x| open || here == Some(&x.id));
        let rows: Vec<AnyElement> = shown.map(|x| self.row(FOLDER, x, cx)).collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(1.))
            .mt(px(6.))
            .child(self.folder_head(folder, &key, open, cx))
            .children(rows)
            .into_any_element()
    }

    fn folder_side(folder: &Folder, open: bool, cx: &Context<Self>) -> AnyElement {
        let urgent = folder.threads.iter().max_by_key(|x| urgency(x));
        let count = div().flex_none().text_size(px(11.)).text_color(Theme::of(cx).faint);
        match urgent.filter(|x| !open && urgency(x) > 0) {
            Some(thread) => Self::status(thread, cx),
            None => count.child(folder.threads.len().to_string()).into_any_element(),
        }
    }

    fn folder_head(&self, folder: &Folder, key: &str, open: bool, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let project = folder.project.clone();
        let body = project.as_ref().filter(|_| self.menu(key, cx)).map(|id| {
            let body = Self::folder_menu(id, folder.pinned, cx);
            popover("folder-menu", Side::BelowLeft, body, self.closer(key), cx)
        });
        let new = icon_button(format!("{key}-new"), Icon::Compose, "New thread here", cx)
            .size(px(22.))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.show(View::Draft(project.clone()), cx);
            }));
        let hidden = div().absolute().right(px(4.)).invisible();
        let new = hidden.group_hover("heading", gpui::Styled::visible).child(new);
        let side = div().group_hover("heading", gpui::Styled::invisible);
        let name = folder.name.clone();
        let base = Self::head(key, key.to_owned(), &name, open, cx)
            .child(project_badge(&name, 15., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
            .when(folder.pinned, |s| s.child(icon(Icon::Pin, 11., t.faint)))
            .child(side.child(Self::folder_side(folder, open, cx)))
            .child(new)
            .children(body);
        Self::folder_drag(base, folder, cx)
    }

    fn folder_drag(base: Stateful<Div>, folder: &Folder, cx: &Context<Self>) -> Stateful<Div> {
        let Some(id) = folder.project.clone() else {
            return base;
        };
        let t = Theme::of(cx);
        let moving = Moving {
            id: id.clone(),
            name: folder.name.clone(),
        };
        base.on_drag(moving, |moving, _, _, cx| cx.new(|_| moving.clone()))
            .drag_over::<Moving>(move |s, _, _, _| s.bg(t.active))
            .on_drop(cx.listener(move |this, moving: &Moving, window, cx| {
                let (project, above) = (moving.id.clone(), Some(id.clone()));
                this.tell(ProjectCall::Place { project, above }, window, cx);
            }))
    }

    fn folder_menu(id: &str, pinned: bool, cx: &Context<Self>) -> Div {
        let (new, page) = (id.to_owned(), format!("project/{id}"));
        let tell = |call: ProjectCall| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                this.no_menu(cx);
                this.tell(call.clone(), window, cx);
            })
        };
        let pin = ProjectCall::Pin {
            project: id.to_owned(),
            pinned: !pinned,
        };
        let archive = ProjectCall::Archive {
            project: id.to_owned(),
            archived: true,
        };
        let pin_name = if pinned { "Unpin project" } else { "Pin project" };
        menu(210., cx)
            .child(
                item("folder-new", Some(Icon::Compose), "New thread", false, cx).on_click(cx.listener(
                    move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.show(View::Draft(Some(new.clone())), cx);
                    },
                )),
            )
            .child(item("folder-pin", Some(Icon::Pin), pin_name, false, cx).on_click(tell(pin)))
            .child(
                item("folder-page", Some(Icon::Gear), "Project settings", false, cx).on_click(cx.listener(
                    move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.go(&page, cx);
                    },
                )),
            )
            .child(div().py(px(4.)).child(rule(cx)))
            .child(item("folder-archive", Some(Icon::Folder), "Archive project", false, cx).on_click(tell(archive)))
    }
}
