use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, SharedString, Stateful, Window, div, px};
use shed_ui_core::{ListPart, ProjectCall, Status, Thread};
use shed_ui_kit::{Icon, Relief, Side, Theme, icon, icon_button, item, menu, popover, rule};

use super::Sidebar;
use super::lines::{is_open, key};
use crate::base::here::View;
use crate::base::look::project_badge;
use crate::base::part::Asks;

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
            .rounded(px(9.))
            .raised(cx)
            .text_color(t.fg)
            .text_size(px(13.))
            .shadow(t.drop(40.))
            .child(self.name.clone())
    }
}

const fn urgency(thread: &Thread) -> u8 {
    match thread.status {
        Status::Approval => 4,
        Status::Failed => 3,
        Status::Starting | Status::Working => 2,
        Status::Idle if thread.unread => 1,
        Status::Idle => 0,
    }
}

impl Sidebar {
    fn project_side(part: &ListPart, open: bool, cx: &Context<Self>) -> AnyElement {
        let urgent = part.threads.iter().max_by_key(|x| urgency(x));
        let count = div().flex_none().text_size(px(11.)).text_color(Theme::of(cx).faint);
        match urgent.filter(|x| !open && urgency(x) > 0) {
            Some(thread) => Self::status(thread, cx),
            None => count.child(part.count.to_string()).into_any_element(),
        }
    }

    fn new_here(part: &ListPart, cx: &Context<Self>) -> Stateful<Div> {
        let project = part.project.clone();
        let (id, about) = (format!("{}-new", key(part)), format!("New thread in {}", part.name));
        icon_button(id, Icon::Compose, about, cx)
            .size(px(22.))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.show(View::Draft(project.clone()), cx);
            }))
    }

    pub(super) fn project_head(&self, part: &ListPart, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let key = key(part);
        let open = is_open(part, &self.own.folds);
        let id = part.project.clone();
        let known = id.as_deref().and_then(|id| self.here.read(cx).project(id));
        let own = id.is_none() || known.is_some();
        let pinned = known.is_some_and(|p| p.pinned);
        let menu_here = format!("folder-{}", id.as_deref().unwrap_or_default());
        let body = id.as_ref().filter(|_| own && self.menu(&menu_here, cx)).map(|id| {
            let body = Self::folder_menu(id, pinned, cx);
            popover("folder-menu", Side::BelowLeft, body, self.closer(&menu_here), cx)
        });
        let new = Self::new_here(part, cx);
        let hidden = div().absolute().right(px(4.)).invisible();
        let new = hidden.group_hover("heading", gpui::Styled::visible).child(new);
        let side = div().when(own, |s| s.group_hover("heading", gpui::Styled::invisible));
        let base = div()
            .id(SharedString::from(key.clone()))
            .group("heading")
            .relative()
            .role(gpui::accesskit::Role::Button)
            .aria_label(format!("{}, {} threads", part.name, part.count))
            .aria_expanded(open)
            .flex()
            .items_center()
            .gap(px(6.))
            .mt(px(6.))
            .min_h(px(28.))
            .py(px(4.))
            .px(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(move |s| s.bg(t.hover))
            .on_click(cx.listener(move |this, _, _, cx| this.turn(&key, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| this.toggle_menu(menu_here.clone(), cx)),
            )
            .child(icon(if open { Icon::Down } else { Icon::Right }, 12., t.faint))
            .child(project_badge(&part.name, 15., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .child(part.name.clone()),
            )
            .when(pinned, |s| s.child(icon(Icon::Pin, 11., t.faint)))
            .child(side.child(Self::project_side(part, open, cx)))
            .children(own.then_some(new))
            .children(body);
        if own { Self::project_drag(base, part, cx) } else { base }
    }

    fn project_drag(base: Stateful<Div>, part: &ListPart, cx: &Context<Self>) -> Stateful<Div> {
        let Some(id) = part.project.clone() else {
            return base;
        };
        let t = Theme::of(cx);
        let moving = Moving {
            id: id.clone(),
            name: part.name.clone(),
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
