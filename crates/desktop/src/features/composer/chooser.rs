use gpui::prelude::*;
use gpui::{App, Context, Entity, Focusable as _, Subscription, WeakEntity, Window, div, px};
use shed_ui_core::{Access, Named, ThreadCall, fmt};
use shed_ui_kit::{Field, FieldEvent, Icon, Theme, icon, item, menu_label, rule};

use super::Composer;
use crate::base::here::{Here, Wish};
use crate::base::part::{Asks, cover};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Which {
    Model,
    Effort,
    Access,
    Branch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Model(String, String),
    Effort(String),
    Access(Access),
    Branch(bool, Option<String>),
}

struct Offer {
    name: String,
    on: bool,
    choice: Choice,
}

pub(super) struct Chooser {
    here: Entity<Here>,
    composer: WeakEntity<Composer>,
    field: Entity<Field>,
    offers: Vec<Offer>,
    at: usize,
    _held: Subscription,
}

impl Asks for Chooser {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Composer {
    pub(super) fn take(&mut self, choice: Choice, window: &Window, cx: &mut Context<Self>) {
        match choice {
            Choice::Model(agent, model) => {
                self.also.clear();
                let (id, to) = (model.clone(), agent.clone());
                let open = self.here.read(cx).open.as_ref();
                let other = open.is_some_and(|o| o.thread.agent != agent);
                self.choose(
                    window,
                    cx,
                    |thread| {
                        if other {
                            let model = Some(model).filter(|m| !m.is_empty());
                            ThreadCall::SetAgent {
                                thread,
                                agent: to,
                                model,
                            }
                        } else {
                            ThreadCall::SetModel { thread, model }
                        }
                    },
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
            }
            Choice::Effort(effort) => {
                let next = effort.clone();
                self.choose(
                    window,
                    cx,
                    |thread| ThreadCall::SetEffort { thread, effort },
                    |this, cx| this.pick(|choice| choice.effort = Some(next), cx),
                );
            }
            Choice::Access(access) => self.choose(
                window,
                cx,
                |thread| ThreadCall::SetAccess { thread, access },
                |this, cx| this.pick(|choice| choice.access = access, cx),
            ),
            Choice::Branch(worktree, base) => {
                self.pick(|choice| choice.worktree = worktree, cx);
                self.base = base;
                self.no_menu(cx);
                cx.notify();
            }
        }
    }

    fn model_offers(&self, cx: &App) -> Vec<Offer> {
        let here = self.here.read(cx);
        let open = here.open.as_ref().map(|o| &o.thread);
        let (agent, model) = match open {
            Some(x) => (Some(&x.agent), x.model.as_ref()),
            None => (here.choice.agent.as_ref(), here.choice.model.as_ref()),
        };
        let first = Named {
            id: String::new(),
            name: "Default model".into(),
        };
        let agents = here.snap.agents.iter().filter(|a| a.installed);
        let mut out = Vec::new();
        for a in agents {
            let mine = Some(&a.id) == agent;
            for m in (open.is_none() || !mine).then_some(&first).into_iter().chain(&a.models) {
                out.push(Offer {
                    name: format!("{} · {}", fmt::agent_name(&a.id), m.name),
                    on: mine && model.map_or("", String::as_str) == m.id,
                    choice: Choice::Model(a.id.clone(), m.id.clone()),
                });
            }
        }
        out
    }

    fn effort_offers(&self, cx: &App) -> Vec<Offer> {
        let here = self.here.read(cx);
        let open = here.open.as_ref().map(|o| &o.thread);
        let (agent, now) = match open {
            Some(x) => (Some(&x.agent), x.effort.as_ref()),
            None => (here.choice.agent.as_ref(), here.choice.effort.as_ref()),
        };
        let known = here.snap.agents.iter().find(|a| Some(&a.id) == agent);
        let efforts = known.into_iter().flat_map(|a| &a.efforts);
        efforts
            .map(|e| Offer {
                name: e.clone(),
                on: now == Some(e),
                choice: Choice::Effort(e.clone()),
            })
            .collect()
    }

    fn access_offers(&self, cx: &App) -> Vec<Offer> {
        let here = self.here.read(cx);
        let now = here.open.as_ref().map_or(here.choice.access, |o| o.thread.access);
        let known = [
            ("Ask before commands and edits", Access::Ask),
            ("Full access: never ask", Access::Full),
        ];
        let offer = |(name, access): (&str, Access)| Offer {
            name: name.into(),
            on: now == access,
            choice: Choice::Access(access),
        };
        known.into_iter().map(offer).collect()
    }

    fn branch_offers(&self, cx: &App) -> Vec<Offer> {
        let tree = self.here.read(cx).choice.worktree || !self.also.is_empty();
        let offer = |name: String, worktree: bool, base: Option<String>| Offer {
            name,
            on: tree == worktree && (!tree || self.base == base),
            choice: Choice::Branch(worktree, base),
        };
        let own = [
            offer("Current checkout".into(), false, None),
            offer("New worktree".into(), true, None),
        ];
        let from = self.branches.iter();
        let from = from.map(|b| offer(format!("New worktree from {b}"), true, Some(b.clone())));
        own.into_iter().chain(from).collect()
    }

    pub(super) fn open_chooser(&self, which: Which, window: &Window, cx: &mut Context<Self>) {
        self.no_menu(cx);
        let (hint, offers) = match which {
            Which::Model => ("Search models", self.model_offers(cx)),
            Which::Effort => ("Search efforts", self.effort_offers(cx)),
            Which::Branch => ("Search branches", self.branch_offers(cx)),
            Which::Access => ("What the agent may do", self.access_offers(cx)),
        };
        let field = cx.new(|cx| {
            let mut field = Field::new(hint, cx);
            field.choosing = true;
            field
        });
        let focus = field.focus_handle(cx);
        let (here, composer) = (self.here.clone(), cx.weak_entity());
        let view = cx.new(|cx| Chooser {
            here,
            composer,
            _held: cx.subscribe_in(&field, window, |this: &mut Chooser, _, event, window, cx| {
                this.typed(*event, window, cx);
            }),
            field,
            at: offers.iter().position(|o| o.on).unwrap_or_default(),
            offers,
        });
        cover(&self.here, 460., &view, Some(focus), cx);
    }
}

fn hits(query: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| name.contains(w))
}

impl Chooser {
    fn shown(&self, cx: &App) -> Vec<&Offer> {
        let query = self.field.read(cx).text();
        self.offers.iter().filter(|o| hits(query, &o.name)).collect()
    }

    fn typed(&mut self, event: FieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FieldEvent::Changed => self.at = 0,
            FieldEvent::Move(down) => {
                let count = self.shown(cx).len().max(1);
                self.at = (self.at + if down { 1 } else { count - 1 }) % count;
            }
            FieldEvent::Submit => {
                let choice = self.shown(cx).get(self.at).map(|o| o.choice.clone());
                if let Some(choice) = choice {
                    self.take(choice, window, cx);
                }
            }
            FieldEvent::Escape => self.wish(Wish::Dismiss, cx),
            FieldEvent::Focused | FieldEvent::Files | FieldEvent::Take => {}
        }
        cx.notify();
    }

    fn take(&self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.wish(Wish::Dismiss, cx);
        let done = self.composer.update(cx, |composer, cx| {
            composer.take(choice, window, cx);
            composer.focus(window, cx);
        });
        drop(done);
    }
}

impl Render for Chooser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let rows: Vec<_> = self
            .shown(cx)
            .into_iter()
            .enumerate()
            .map(|(i, offer)| {
                let choice = offer.choice.clone();
                item(("choice", i), None, offer.name.clone(), i == self.at, cx)
                    .when(offer.on, |s| s.child(icon(Icon::Check, 13., t.primary)))
                    .on_click(cx.listener(move |this, _, window, cx| this.take(choice.clone(), window, cx)))
            })
            .collect();
        let none = rows.is_empty();
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(44.))
            .px(px(14.))
            .child(icon(Icon::Search, 15., t.faint))
            .child(div().flex_1().min_w_0().child(self.field.clone()));
        let list = div()
            .id("choices")
            .flex()
            .flex_col()
            .max_h(px(380.))
            .overflow_y_scroll()
            .p(px(6.))
            .children(rows)
            .when(none, |s| s.child(menu_label("Nothing to choose here", cx)));
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .child(head)
            .child(rule(cx))
            .child(list)
    }
}
