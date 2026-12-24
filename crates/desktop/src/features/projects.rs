use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, Focusable as _, PathPromptOptions, Subscription, Window, actions, div, px};
use shed_ui_core::{ProjectCall, Reply};
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, Theme, button, icon, segment};

use crate::base::feature::{Feature, Key, Offer};
use crate::base::here::{Here, News, View, Wish};
use crate::base::look::{boxed, cancel, feet, field, titled};
use crate::base::part::{Asks, Part, cover, on, open};

const FOLDER: &str = "Folder, such as ~/Projects/app";

actions!(projects, [PickFolder, AddProject]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<PickFolder>("project", "Add a project", "cmd-o", 14).item("File", 11, "Add Project…")],
    offers: &[Offer::new::<AddProject>("Add project", Icon::Plus, 6)],
    ..Feature::new(open::<Projects>)
};

/// Adding projects.
pub struct Projects {
    here: Entity<Here>,
    busy: bool,
}

impl Asks for Projects {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Projects {
    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { here, busy: false }
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(news, News::AddProject) {
            Adding::cover(&self.here, cx.entity(), window, cx);
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, PickFolder>(root, this, |_, window, cx| pick_folder(&cx.entity(), window, cx));
        on::<_, AddProject>(root, this, |this, _, cx| this.tell_all(News::AddProject, cx))
    }
}

impl Projects {
    fn make(&mut self, command: ProjectCall, window: &Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        self.ask_or(
            command,
            window,
            cx,
            |this, reply, _, cx| {
                this.busy = false;
                if let Reply::Project { project } = reply {
                    this.show(View::Draft(Some(project.id)), cx);
                }
            },
            |this, why, _, cx| {
                this.busy = false;
                this.notice(why, true, cx);
            },
        );
    }
}

fn pick_folder(projects: &Entity<Projects>, window: &Window, cx: &mut App) {
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some("Add".into()),
    });
    let projects = projects.downgrade();
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.first().map(|p| p.display().to_string()) else {
                return;
            };
            projects
                .update_in(cx, |this, window, cx| this.make(ProjectCall::Add { path }, window, cx))
                .ok();
        })
        .detach();
}

struct Adding {
    here: Entity<Here>,
    projects: Entity<Projects>,
    folder: Entity<Field>,
    parent: Entity<Field>,
    clone: bool,
    _held: [Subscription; 2],
}

impl Asks for Adding {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Adding {
    fn cover(here: &Entity<Here>, projects: Entity<Projects>, window: &Window, cx: &mut App) {
        let folder = field(FOLDER, String::new(), false, cx);
        let parent = field("Clone into, such as ~/Projects", String::new(), false, cx);
        let focus = folder.focus_handle(cx);
        let view = cx.new(|cx| Self {
            here: here.clone(),
            projects,
            _held: [&folder, &parent].map(|f| {
                cx.subscribe_in(f, window, |this: &mut Self, _, event, window, cx| match event {
                    FieldEvent::Submit => this.add(window, cx),
                    FieldEvent::Escape => this.wish(Wish::Dismiss, cx),
                    _ => {}
                })
            }),
            folder,
            parent,
            clone: false,
        });
        cover(here, 480., &view, Some(focus), cx);
    }

    fn add(&self, window: &Window, cx: &mut Context<Self>) {
        let read = |field: &Entity<Field>| field.read(cx).text().to_owned();
        let (first, parent) = (read(&self.folder), read(&self.parent));
        if first.trim().is_empty() || self.projects.read(cx).busy {
            return;
        }
        let command = if self.clone {
            ProjectCall::Clone { url: first, parent }
        } else {
            ProjectCall::Add { path: first }
        };
        self.projects
            .update(cx, |projects, cx| projects.make(command, window, cx));
    }
}

impl Render for Adding {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let (clone, busy) = (self.clone, self.projects.read(cx).busy);
        let tab = |id, label: &'static str, on: bool| {
            segment(id, label, clone == on, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.clone = on;
                let hint = if on { "Repository address" } else { FOLDER };
                this.folder.update(cx, |f, cx| {
                    f.set_placeholder(hint);
                    cx.notify();
                });
                cx.notify();
            }))
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(18.))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(tab("folder", "Folder", false))
                    .child(tab("clone", "Clone", true)),
            )
            .child(boxed(&self.folder, cx))
            .when(clone, |s| s.child(boxed(&self.parent, cx)))
            .when(!clone, |s| {
                s.child(
                    div()
                        .id("browse")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .text_color(t.info)
                        .child(icon(Icon::Folder, 14., t.info))
                        .child("Choose a folder…")
                        .on_click(cx.listener(|this, _, window, cx| pick_folder(&this.projects, window, cx))),
                )
            });
        let label = match (busy, clone) {
            (true, _) => "Working…",
            (false, true) => "Clone and add",
            (false, false) => "Add project",
        };
        let add = button("project-ok", label, Kind::Primary, cx)
            .when(busy, |s| s.opacity(0.5))
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        titled("Add project", &self.here, cx)
            .child(body)
            .child(feet().child(cancel(&self.here, cx)).child(add))
    }
}
