use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Window, div, px};
use shed_ui_core::{Access, Command, Defaults, GitCall, Named, ThreadCall, fmt};
use shed_ui_kit::{Icon, Theme, icon, item, menu, menu_label, rule};

use super::Composer;
use crate::base::here::News;
use crate::base::part::Asks;

impl Composer {
    fn choose<C: Into<Command>>(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        thread: impl FnOnce(String) -> C,
        draft: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        self.no_menu(cx);
        if let Some(id) = self.thread_id(cx) {
            self.tell(thread(id), window, cx);
        } else {
            draft(self, cx);
            let own = self.project(cx).is_some_and(|p| p.defaults.is_some());
            if !own {
                let defaults = self.here.read(cx).choice.clone();
                self.tell(ThreadCall::SetDefaults { defaults }, window, cx);
            }
        }
        cx.notify();
    }

    fn pick(&self, change: impl FnOnce(&mut Defaults), cx: &mut Context<Self>) {
        self.here.update(cx, |here, cx| {
            change(&mut here.choice);
            cx.notify();
        });
    }

    fn model_row(agent: &str, m: &Named, on: bool, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let key = format!("model-{agent}-{}", m.id);
        let (agent, id) = (agent.to_owned(), m.id.clone());
        item(key, None, m.name.clone(), on, cx)
            .when(on, |s| s.child(icon(Icon::Check, 13., t.primary)))
            .on_click(cx.listener(move |this, _, window, cx| {
                let (agent, id) = (agent.clone(), id.clone());
                let model = id.clone();
                this.choose(
                    window,
                    cx,
                    |thread| ThreadCall::SetModel { thread, model },
                    |this, cx| {
                        this.pick(
                            |choice| {
                                if choice.agent.as_ref() != Some(&agent) {
                                    choice.effort = None;
                                }
                                choice.agent = Some(agent);
                                choice.model = Some(id).filter(|i| !i.is_empty());
                            },
                            cx,
                        );
                    },
                );
            }))
            .into_any_element()
    }

    pub(super) fn model_menu(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let open = self.here.read(cx).open.as_ref().map(|o| &o.thread);
        let (agent, model) = match open {
            Some(x) => (Some(&x.agent), x.model.as_ref()),
            None => (
                self.here.read(cx).choice.agent.as_ref(),
                self.here.read(cx).choice.model.as_ref(),
            ),
        };
        let agents = &self.here.read(cx).snap.agents;
        let shown = agents
            .iter()
            .filter(|a| a.installed && (open.is_none() || Some(&a.id) == agent));
        let mut rows: Vec<AnyElement> = Vec::new();
        for a in shown {
            rows.push(menu_label(fmt::agent_name(&a.id), cx).into_any_element());
            let mine = Some(&a.id) == agent;
            let first = Named {
                id: String::new(),
                name: "Default model".into(),
            };
            let default = open.is_none().then_some(&first);
            for m in default.into_iter().chain(&a.models) {
                let on = mine && model.map_or("", String::as_str) == m.id;
                rows.push(Self::model_row(&a.id, m, on, cx));
            }
        }
        if open.is_some() && rows.len() == 1 {
            rows.push(
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .text_color(t.muted)
                    .child("Models show after the first turn")
                    .into_any_element(),
            );
        }
        let list = div()
            .id("models")
            .flex()
            .flex_col()
            .max_h(px(420.))
            .overflow_y_scroll()
            .children(rows);
        menu(300., cx).child(list)
    }

    pub(super) fn effort_menu(efforts: &[String], now: Option<&String>, cx: &Context<Self>) -> Div {
        let rows = efforts.iter().map(|e| {
            let effort = e.clone();
            item(format!("effort-{e}"), None, e.clone(), now == Some(e), cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    let (a, b) = (effort.clone(), effort.clone());
                    this.choose(
                        window,
                        cx,
                        |thread| ThreadCall::SetEffort { thread, effort: a },
                        |this, cx| this.pick(|choice| choice.effort = Some(b), cx),
                    );
                },
            ))
        });
        menu(180., cx).child(menu_label("Effort", cx)).children(rows)
    }

    pub(super) fn access_menu(now: Access, cx: &Context<Self>) -> Div {
        let row = |id: &'static str, glyph, label: &'static str, access: Access| {
            item(id, Some(glyph), label, now == access, cx).on_click(cx.listener(move |this, _, window, cx| {
                this.choose(
                    window,
                    cx,
                    |thread| ThreadCall::SetAccess { thread, access },
                    |this, cx| this.pick(|choice| choice.access = access, cx),
                );
            }))
        };
        menu(300., cx)
            .child(row(
                "access-ask",
                Icon::Lock,
                "Ask before commands and edits",
                Access::Ask,
            ))
            .child(row("access-full", Icon::Unlock, "Full access: never ask", Access::Full))
    }

    pub(super) fn mode_menu(&self, cx: &Context<Self>) -> Div {
        let Some(open) = &self.here.read(cx).open else {
            return menu(200., cx);
        };
        let rows = open.modes.iter().map(|m| {
            let (thread, mode) = (open.thread.id.clone(), m.id.clone());
            item(
                format!("mode-{mode}"),
                None,
                m.name.clone(),
                Some(&m.id) == open.mode.as_ref(),
                cx,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.no_menu(cx);
                this.tell(
                    ThreadCall::SetMode {
                        thread: thread.clone(),
                        mode: mode.clone(),
                    },
                    window,
                    cx,
                );
            }))
        });
        menu(240., cx).child(menu_label("Mode", cx)).children(rows)
    }

    pub(super) fn where_menu(&self, cx: &Context<Self>) -> Div {
        let pick = |worktree: bool, base: Option<String>| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
                let base = base.clone();
                this.choose(
                    window,
                    cx,
                    |thread| GitCall::Status { thread },
                    |this, cx| {
                        this.pick(|choice| choice.worktree = worktree, cx);
                        this.base = base;
                    },
                );
            })
        };
        let on = self.here.read(cx).choice.worktree;
        let from = self.branches.iter().map(|b| {
            item(
                format!("base-{b}"),
                None,
                format!("From {b}"),
                on && self.base.as_ref() == Some(b),
                cx,
            )
            .on_click(pick(true, Some(b.clone())))
        });
        let branches = div()
            .id("bases")
            .flex()
            .flex_col()
            .max_h(px(240.))
            .overflow_y_scroll()
            .children(from);
        menu(300., cx)
            .child(item("where-here", Some(Icon::Branch), "Current checkout", !on, cx).on_click(pick(false, None)))
            .child(
                item(
                    "where-tree",
                    Some(Icon::Tree),
                    "New worktree",
                    on && self.base.is_none(),
                    cx,
                )
                .on_click(pick(true, None)),
            )
            .child(div().py(px(4.)).child(rule(cx)))
            .child(menu_label("Start the worktree from", cx))
            .child(branches)
    }

    pub(super) fn project_menu(&self, cx: &Context<Self>) -> Div {
        let now = self.place(cx);
        let rows = self.here.read(cx).snap.projects.iter().map(|p| {
            let id = p.id.clone();
            item(
                format!("project-{id}"),
                Some(Icon::Folder),
                p.name.clone(),
                now.as_ref() == Some(&p.id),
                cx,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.no_menu(cx);
                this.enter(id.clone(), window, cx);
                this.focus(window, cx);
                cx.notify();
            }))
        });
        menu(260., cx)
            .child(menu_label("Project", cx))
            .children(rows)
            .child(div().py(px(4.)).child(rule(cx)))
            .child(
                item("project-add", Some(Icon::Plus), "Add project…", false, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.tell_all(News::AddProject, cx))),
            )
    }
}
