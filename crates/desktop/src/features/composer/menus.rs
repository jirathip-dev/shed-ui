use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, Div, Window, div, px};
use shed_ui_core::call::Picked;
use shed_ui_core::{Access, Command, Defaults, Named, ThreadCall, fmt};
use shed_ui_kit::{Icon, Theme, icon, item, menu, menu_label, rule};

use super::Composer;
use super::chooser::{Choice, Which};
use crate::base::here::News;
use crate::base::part::Asks;

impl Composer {
    pub(super) fn choose<C: Into<Command>>(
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

    pub(super) fn pick(&self, change: impl FnOnce(&mut Defaults), cx: &mut Context<Self>) {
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
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let (agent, id) = (agent.clone(), id.clone());
                if event.modifiers().shift && this.thread_id(cx).is_none() {
                    let model = Some(id).filter(|i| !i.is_empty());
                    this.pick_also(Picked { agent, model }, cx);
                    return;
                }
                this.take(Choice::Model(agent, id), window, cx);
            }))
            .into_any_element()
    }

    fn no_models(cx: &Context<Self>) -> AnyElement {
        div()
            .px(px(8.))
            .py(px(6.))
            .text_color(Theme::of(cx).muted)
            .child("Models show after the first turn")
            .into_any_element()
    }

    pub(super) fn model_menu(&self, cx: &Context<Self>) -> Div {
        let open = self.here.read(cx).open.as_ref().map(|o| &o.thread);
        let (agent, model) = match open {
            Some(x) => (Some(&x.agent), x.model.as_ref()),
            None => (
                self.here.read(cx).choice.agent.as_ref(),
                self.here.read(cx).choice.model.as_ref(),
            ),
        };
        let agents = &self.here.read(cx).snap.agents;
        let mut shown: Vec<_> = agents.iter().filter(|a| a.installed).collect();
        if open.is_some() {
            shown.sort_by_key(|a| Some(&a.id) != agent);
        }
        let mut rows: Vec<AnyElement> = Vec::new();
        for a in shown {
            let mine = Some(&a.id) == agent;
            let name = fmt::agent_name(&a.id);
            let label = if open.is_some() && !mine {
                format!("Go on with {name}")
            } else {
                name
            };
            rows.push(menu_label(label, cx).into_any_element());
            if open.is_some() && mine && a.models.is_empty() {
                rows.push(Self::no_models(cx));
            }
            let first = Named {
                id: String::new(),
                name: "Default model".into(),
            };
            let default = (open.is_none() || !mine).then_some(&first);
            for m in default.into_iter().chain(&a.models) {
                let main = mine && model.map_or("", String::as_str) == m.id;
                let same = |p: &Picked| p.agent == a.id && p.model.as_deref().unwrap_or_default() == m.id;
                let on = main || open.is_none() && self.also.iter().any(same);
                rows.push(Self::model_row(&a.id, m, on, cx));
            }
        }
        let list = div()
            .id("models")
            .flex()
            .flex_col()
            .max_h(px(420.))
            .overflow_y_scroll()
            .children(rows);
        let hint = open.is_none() && !self.branches.is_empty();
        let search = item("search-models", Some(Icon::Search), "Search models…", false, cx)
            .on_click(cx.listener(|this, _, window, cx| this.open_chooser(Which::Model, window, cx)));
        menu(300., cx).child(search).child(list).when(hint, |s| {
            s.child(div().py(px(4.)).child(rule(cx)))
                .child(menu_label("⇧-click to ask several, each in its own worktree", cx))
        })
    }

    pub(super) fn effort_menu(efforts: &[String], now: Option<&String>, cx: &Context<Self>) -> Div {
        let rows = efforts.iter().map(|e| {
            let effort = e.clone();
            item(format!("effort-{e}"), None, e.clone(), now == Some(e), cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.take(Choice::Effort(effort.clone()), window, cx);
                },
            ))
        });
        menu(180., cx).child(menu_label("Effort", cx)).children(rows)
    }

    pub(super) fn access_menu(now: Access, cx: &Context<Self>) -> Div {
        let row = |id: &'static str, glyph, label: &'static str, access: Access| {
            item(id, Some(glyph), label, now == access, cx).on_click(cx.listener(move |this, _, window, cx| {
                this.take(Choice::Access(access), window, cx);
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
        let (modes, picked) = self.offered(cx);
        let open = self.here.read(cx).open.is_some();
        let own = (!open).then(|| (None, "By the access".to_owned()));
        let modes = modes.into_iter().map(|m| (Some(m.id), m.name));
        let rows = own.into_iter().chain(modes).map(|(mode, name)| {
            let id = format!("mode-{}", mode.as_deref().unwrap_or("own"));
            item(id, None, name, mode == picked, cx).on_click(cx.listener(move |this, _, window, cx| {
                this.no_menu(cx);
                this.take_mode(mode.clone(), window, cx);
            }))
        });
        menu(240., cx).child(menu_label("Mode", cx)).children(rows)
    }

    fn take_mode(&mut self, mode: Option<String>, window: &Window, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        match (&here.open, mode) {
            (Some(open), Some(mode)) => {
                let thread = open.thread.id.clone();
                self.tell(ThreadCall::SetMode { thread, mode }, window, cx);
            }
            (_, mode) => self.moded = here.choice.agent.clone().zip(mode),
        }
        cx.notify();
    }

    pub(super) fn where_menu(&self, cx: &Context<Self>) -> Div {
        let pick = |worktree: bool, base: Option<String>| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
                this.take(Choice::Branch(worktree, base.clone()), window, cx);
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
        let rows = self.here.read(cx).snap.choices().map(|p| {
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
                this.enter(Some(id.clone()), window, cx);
                this.focus(window, cx);
                cx.notify();
            }))
        });
        menu(260., cx)
            .child(menu_label("Project", cx))
            .children(rows)
            .child(div().py(px(4.)).child(rule(cx)))
            .child(
                item("project-none", Some(Icon::Chat), "No project", now.is_none(), cx).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.no_menu(cx);
                        this.enter(None, window, cx);
                        this.focus(window, cx);
                        cx.notify();
                    },
                )),
            )
            .child(
                item("project-add", Some(Icon::Plus), "Add project…", false, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.tell_all(News::AddProject, cx))),
            )
    }
}
