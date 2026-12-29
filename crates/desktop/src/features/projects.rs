use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, Focusable as _, PathPromptOptions, Subscription, Window, actions, div, px};
use shed_ui_core::{ProjectCall, Reply};
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, Theme, button, icon, segment, switch};

use crate::base::feature::{Feature, Key, Offer};
use crate::base::here::{Here, News, View, Wish};
use crate::base::look::{boxed, cancel, feet, field, titled};
use crate::base::part::{Asks, Part, cover, on, open};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Folder,
    Clone,
    New,
}

impl Way {
    const ALL: [Self; 3] = [Self::Folder, Self::Clone, Self::New];

    fn words(self) -> [&'static str; 5] {
        match self {
            Self::Folder => ["folder", "Folder", "Folder, such as ~/Projects/app", "", "Add project"],
            Self::Clone => [
                "clone",
                "Clone",
                "Repository address",
                "Clone into, such as ~/Projects",
                "Clone and add",
            ],
            Self::New => [
                "new",
                "New",
                "Name, such as app",
                "Create in, such as ~/Projects",
                "Create",
            ],
        }
    }
}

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
    way: Way,
    publish: bool,
    _held: [Subscription; 2],
}

impl Asks for Adding {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Adding {
    fn cover(here: &Entity<Here>, projects: Entity<Projects>, window: &Window, cx: &mut App) {
        let [_, _, hint, ..] = Way::Folder.words();
        let folder = field(hint, String::new(), false, cx);
        let parent = field("", "~/Projects".to_owned(), false, cx);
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
            way: Way::Folder,
            publish: false,
        });
        cover(here, 480., &view, Some(focus), cx);
    }

    fn add(&self, window: &Window, cx: &mut Context<Self>) {
        let read = |field: &Entity<Field>| field.read(cx).text().to_owned();
        let (first, parent) = (read(&self.folder), read(&self.parent));
        if first.trim().is_empty() || self.projects.read(cx).busy {
            return;
        }
        let command = match self.way {
            Way::Folder => ProjectCall::Add {
                path: first.trim().to_owned(),
            },
            Way::Clone => ProjectCall::Clone { url: first, parent },
            Way::New => ProjectCall::New {
                name: first,
                parent,
                publish: self.publish,
            },
        };
        self.projects
            .update(cx, |projects, cx| projects.make(command, window, cx));
    }

    fn turn(&mut self, way: Way, cx: &mut Context<Self>) {
        self.way = way;
        let [_, _, first, second, _] = way.words();
        for (field, hint) in [(&self.folder, first), (&self.parent, second)] {
            field.update(cx, |f, cx| {
                f.set_placeholder(hint);
                cx.notify();
            });
        }
        cx.notify();
    }
}

impl Render for Adding {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let (now, busy) = (self.way, self.projects.read(cx).busy);
        let tabs = Way::ALL.map(|way| {
            let [id, label, ..] = way.words();
            segment(id, label, now == way, cx).on_click(cx.listener(move |this, _, _, cx| this.turn(way, cx)))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(18.))
            .child(div().flex().gap(px(4.)).children(tabs))
            .child(boxed(&self.folder, cx))
            .when(now != Way::Folder, |s| s.child(boxed(&self.parent, cx)))
            .when(now == Way::New, |s| {
                let flip = cx.listener(|this, _, _, cx| {
                    this.publish = !this.publish;
                    cx.notify();
                });
                let line = div().flex().items_center().justify_between().text_color(t.muted);
                let hint = "Also as a private repository on GitHub";
                s.child(
                    line.child(hint)
                        .child(switch("on-github", hint, self.publish, cx).on_click(flip)),
                )
            })
            .when(now == Way::Folder, |s| {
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
        let [.., ok] = now.words();
        let label = if busy { "Working…" } else { ok };
        let add = button("project-ok", label, Kind::Primary, cx)
            .when(busy, |s| s.opacity(0.5))
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        titled("Add project", &self.here, cx)
            .child(body)
            .child(feet().child(cancel(&self.here, cx)).child(add))
    }
}
