use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Hsla, MouseButton, Window, div, px};
use shed_ui_client::Link;
use shed_ui_core::Project;
use shed_ui_kit::{Icon, Kind, Theme, UI, button, dialog, icon, icon_button, toast};

use super::split::{Split, split};
use super::workspace::Workspace;
use crate::base::here::{Here, News, View};
use crate::base::keys::{CloseWindow, Dismiss};
use crate::base::look::{COLUMN, WIDE, control_mark, project_badge};
use crate::base::part::{Asks, Slot, fill};
use crate::base::prefs::Edge;
use crate::base::stops::name;

impl Render for Edge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn grip(kind: Edge, cx: &App) -> impl IntoElement + use<> {
    let t = Theme::of(cx);
    div()
        .id(if kind == Edge::Sidebar {
            "grip-sidebar"
        } else {
            "grip-panel"
        })
        .flex_none()
        .w(px(5.))
        .mx(px(-2.))
        .h_full()
        .cursor_col_resize()
        .hover(move |s| s.bg(t.input))
        .on_drag(kind, |kind, _, _, cx| cx.new(|_| *kind))
}

fn bar(text: String, color: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .mx(px(16.))
        .mb(px(8.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(shed_ui_kit::alpha(color, 0.10))
        .text_color(color)
        .child(icon(Icon::Alert, 15., color))
        .child(div().flex_1().min_w_0().child(text))
}

fn crumb(p: &Project, cx: &gpui::App) -> impl IntoElement + use<> {
    let t = Theme::of(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .child(project_badge(&p.name, 18., cx))
        .child(div().text_color(t.muted).child(p.name.clone()))
        .child(div().text_color(t.faint).child("/"))
}

impl Workspace {
    fn resize(here: &mut Here, kind: Edge, at: gpui::Point<gpui::Pixels>, window: &Window, cx: &mut Context<Here>) {
        let width = window.viewport_size().width;
        let (x, right) = (f32::from(at.x), f32::from(width - at.x));
        match kind {
            Edge::Sidebar => here.prefs.sidebar = x.clamp(208., 420.),
            Edge::Panel => {
                let room = f32::from(width) - here.side().unwrap_or_default();
                here.prefs.panel = split(room, right).panel;
            }
        }
        cx.notify();
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.dragged.take().is_some() {
            self.set_prefs(|_| (), cx);
        }
    }

    fn heading(&self, cx: &App) -> (String, Option<Project>) {
        let here = self.here.read(cx);
        let named = |id: &str| here.project(id).cloned();
        match here.view() {
            View::Page(place) => {
                let title = here.page.as_ref().map(|(title, _)| title.clone());
                let title = title.or_else(|| name(here.features, place).map(str::to_owned));
                (title.unwrap_or_default(), None)
            }
            View::Draft(_) => ("New thread".into(), None),
            View::Thread(id) => {
                let listed = here.snap.threads.iter().find(|x| x.id == *id);
                let title = here.open.as_ref().map(|o| &o.thread).or(listed);
                (
                    title.map_or_default(|x| x.title.clone()),
                    listed.and_then(|x| named(x.project.as_deref()?)),
                )
            }
        }
    }

    fn controls(&self, cx: &App) -> bool {
        let here = self.here.read(cx);
        let own = here.snap.threads.iter().find(|t| here.thread_id() == Some(&t.id));
        own.is_some_and(|t| t.control)
    }

    fn toasts(&self, cx: &Context<Self>) -> Div {
        let toasts = self.notices.iter().map(|n| {
            let id = n.id;
            toast(("notice", id), n.text.clone(), n.bad, cx)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.notices.retain(|n| n.id != id);
                    cx.notify();
                }))
                .when(n.undo, |s| {
                    let undo = button(("undo", id), "Undo", Kind::Outline, cx).h(px(24.)).px(px(9.));
                    s.items_center().child(undo.on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.tell_all(News::Undo, cx);
                    })))
                })
        });
        div()
            .absolute()
            .right(px(16.))
            .top(px(56.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(toasts)
    }

    fn room(&self, window: &Window, cx: &App) -> f32 {
        let side = self.here.read(cx).side().unwrap_or_default();
        let wide = f32::from(window.viewport_size().width) - side;
        let shown = self.here.read(cx).open.is_some() && self.details_shown(cx);
        if shown && wide > 860. && wide < COLUMN + 2. * 296. {
            290.
        } else {
            0.
        }
    }

    fn split(&self, window: &Window, cx: &App) -> Split {
        let here = self.here.read(cx);
        let room = f32::from(window.viewport_size().width) - here.side().unwrap_or_default();
        split(room, here.prefs.panel)
    }

    fn main_width(&self, window: &Window, cx: &App) -> f32 {
        let here = self.here.read(cx);
        let split = self.split(window, cx);
        let beside = here.has_panel() && !split.covers;
        let taken = here.side().unwrap_or_default() + if beside { split.panel } else { 0. };
        f32::from(window.viewport_size().width) - taken - self.room(window, cx)
    }

    fn header(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let open = self.here.read(cx).side().is_some();
        let alone = self.here.read(cx).alone.is_some();
        let (title, project) = self.heading(cx);
        let back = self.on_page(cx) && self.back(cx).is_some();
        div()
            .id("header")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(52.))
            .pl(px(if open { 16. } else { 92. }))
            .pr(px(12.))
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
            .when(!open && !alone, |s| {
                s.child(
                    icon_button("show-sidebar", Icon::Sidebar, "Show sidebar (⌘B)", cx)
                        .on_click(cx.listener(|this, _, _, cx| this.set_prefs(|p| p.sidebar_open = true, cx))),
                )
            })
            .when(back, |s| {
                s.child(
                    icon_button("page-back", Icon::Back, "Back", cx)
                        .on_click(cx.listener(|this, _, _, cx| this.leave_page(cx))),
                )
            })
            .children(project.map(|p| crumb(&p, cx)))
            .children(self.controls(cx).then(|| control_mark("bar", 16., cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(title),
            )
            .children(self.header_tools(cx))
    }

    fn banner(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = Theme::of(cx);
        let here = self.here.read(cx);
        let (text, retry) = match (&self.trouble, &here.link) {
            (Some(why), _) => (why.clone(), true),
            (None, Link::Offline) => ("The service stopped answering. Trying again…".into(), false),
            (None, Link::Unpaired) => ("The service does not accept this app's token.".into(), true),
            (None, Link::Online) if here.snap.shed.is_none() => (
                "shed is not running, so agents cannot start. Start it with `shed serve`.".into(),
                false,
            ),
            _ => return None,
        };
        let again = retry.then(|| {
            button("retry", "Try again", Kind::Outline, cx)
                .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx)))
        });
        Some(bar(text, t.bad).children(again))
    }

    fn unkept(&self, cx: &App) -> Option<Div> {
        let color = Theme::of(cx).need;
        self.unkept.clone().map(|why| bar(why, color))
    }

    fn panel(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let t = Theme::of(cx);
        let tab = self.here.read(cx).tab.filter(|_| self.writes(cx))?;
        let body = fill(&self.here, &Slot::Panel(tab), window, cx);
        let split = self.split(window, cx);
        let pane = div()
            .flex()
            .flex_col()
            .w(px(split.panel))
            .h_full()
            .bg(t.bg)
            .border_l_1()
            .border_color(t.border)
            .child(self.panel_bar(tab, cx))
            .child(div().flex().flex_col().flex_1().min_h_0().children(body));
        let frame = div()
            .flex()
            .flex_none()
            .h_full()
            .when(split.covers, |s| {
                s.absolute().top_0().right_0().bottom_0().shadow(t.drop(60.))
            })
            .child(grip(Edge::Panel, cx))
            .child(pane);
        Some(frame)
    }

    fn main(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let own = self.here.read(cx).page_place().filter(|p| p.starts_with("app/"));
        let Some(place) = own.map(str::to_owned) else {
            return fill(&self.here, &Slot::Main, window, cx);
        };
        let page = fill(&self.here, &Slot::Page(place), window, cx);
        let page = div()
            .id("settings")
            .size_full()
            .overflow_y_scroll()
            .px(px(24.))
            .pb(px(40.))
            .child(div().mx_auto().w_full().max_w(px(WIDE)).children(page));
        vec![page.into_any_element()]
    }

    fn center(&self, main: Vec<AnyElement>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let room = px(self.room(window, cx));
        let warning = fill(&self.here, &Slot::Warning, window, cx);
        let body = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(div().flex().flex_col().size_full().pr(room).children(main))
            .children(self.details(window, cx));
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.header(cx))
            .children(self.banner(cx))
            .children(self.unkept(cx))
            .child(body)
            .children(warning)
    }

    fn cover_view(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let open = self.dialog.as_ref()?;
        let body = div().flex().flex_col().min_h_0().child(open.view.clone());
        let this = cx.entity();
        let close = move |window: &mut Window, cx: &mut App| this.update(cx, |this, cx| this.dismiss(window, cx));
        Some(dialog("dialog", open.width, body, close, cx))
    }

    fn keys(&self, root: Div, cx: &Context<Self>) -> Div {
        let root = root
            .on_action(|_: &shed_ui_kit::Copy, _, cx| {
                if let Some(text) = shed_ui_kit::selected(cx) {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
                }
            })
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)));
        let parts = &self.here.read(cx).parts;
        parts.iter().fold(root, |root, part| part.actions(root))
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let split = self.split(window, cx);
        let (wide, beside) = (self.main_width(window, cx), split.panel);
        let covered = self.dialog.is_some() || split.hides(self.here.read(cx).has_panel());
        self.here.update(cx, |here, _| {
            (here.main, here.beside, here.covered) = (wide, beside, covered);
        });
        let main = self.main(window, cx);
        let panel = self.panel(window, cx);
        let side = self.here.read(cx).side().is_some();
        let sidebar = if side {
            fill(&self.here, &Slot::Sidebar, window, cx)
        } else {
            Vec::new()
        };
        let moving = cx.listener(|this, event: &gpui::DragMoveEvent<Edge>, window, cx| {
            let kind = *event.drag(cx);
            let at = event.event.position;
            this.dragged = Some(kind);
            this.here
                .update(cx, |here, cx| Self::resize(here, kind, at, window, cx));
        });
        let base = div()
            .key_context("Workspace")
            .track_focus(&self.focus)
            .relative()
            .flex()
            .size_full()
            .bg(t.bg)
            .text_color(t.fg)
            .font_family(UI)
            .text_size(px(13.))
            .line_height(px(19.))
            .on_drag_move(moving)
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                this.spread(&News::Attach(paths.paths().to_vec()), window, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.let_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.let_go(cx)));
        let over = fill(&self.here, &Slot::Over, window, cx);
        self.keys(base, cx)
            .children(sidebar)
            .when(side, |s| s.child(grip(Edge::Sidebar, cx)))
            .child(self.center(main, window, cx))
            .children(panel)
            .children(self.cover_view(cx))
            .children(over.into_iter().map(|over| gpui::deferred(over).with_priority(3)))
            .child(gpui::deferred(self.toasts(cx)).with_priority(4))
    }
}
