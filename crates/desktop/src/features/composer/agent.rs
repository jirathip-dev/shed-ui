use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, Context, Div, FontWeight, Stateful, div, px};
use shed_ui_core::call::Picked;
use shed_ui_core::{Access, Agent, Hand, Named, fmt};
use shed_ui_kit::{Icon, Side, Theme, breadth, icon, item, menu, menu_label, popover, rule, tip};

use super::Composer;
use crate::base::look::agent_marks;
use crate::base::part::Asks;

const AGENT: &str = "agent";
const FULL: f32 = 12.;
const PLAIN: f32 = 47.;
const ALSO: &str = "also";
const DEEPER: [&str; 5] = ["model", "effort", "mode", "access", ALSO];
const SIGNS: &str = "@ files and threads   # pull requests   / commands";

pub(super) struct Now {
    pub agent: Agent,
    pub id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
}

pub(super) const fn access_name(access: Access) -> &'static str {
    match access {
        Access::Ask => "Ask first",
        Access::Full => "Full access",
    }
}

fn model_name(models: &[Named], id: Option<&String>) -> String {
    let Some(id) = id else { return "Default model".into() };
    let known = models.iter().find(|m| m.id == *id);
    known.map_or_else(|| id.clone(), |m| m.name.clone())
}

impl Composer {
    pub(super) fn now(&self, cx: &App) -> Now {
        let here = self.here.read(cx);
        let choice = &here.choice;
        let draft = (choice.agent.as_ref(), &choice.model, &choice.effort, choice.access);
        let open = here.open.as_ref().map(|o| &o.thread);
        let (id, model, effort, access) = open.map_or(draft, |x| (Some(&x.agent), &x.model, &x.effort, x.access));
        let id = id.cloned().unwrap_or_default();
        let known = here.snap.agents.iter().find(|a| a.id == id).cloned();
        Now {
            agent: known.unwrap_or_default(),
            id,
            model: model.clone(),
            effort: effort.clone(),
            access,
        }
    }

    fn drafts(&self, cx: &App) -> bool {
        self.here.read(cx).open.is_none()
    }

    fn can_ask_more(&self, cx: &App) -> bool {
        self.drafts(cx) && !self.branches.is_empty()
    }

    fn called(now: &Now) -> String {
        if now.id.is_empty() {
            return "No agent installed".into();
        }
        let model = model_name(&now.agent.models, now.model.as_ref());
        format!("{} · {model}", fmt::agent_name(&now.id))
    }

    pub(super) fn agent_width(&self, words: bool, cx: &App) -> f32 {
        let full = self.now(cx).access == Access::Full;
        let more = if self.drafts(cx) && !self.also.is_empty() {
            22.
        } else {
            0.
        };
        let full = match (full, words) {
            (true, true) => 19. + breadth(access_name(Access::Full), FULL, FontWeight::MEDIUM, cx),
            (true, false) => 16.,
            (false, _) => 0.,
        };
        PLAIN + more + full
    }

    pub(super) fn agent_button(&self, words: bool, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let now = self.now(cx);
        let name = format!("{}, {}", Self::called(&now), access_name(now.access).to_lowercase());
        let hand = Hand {
            agent: now.id.clone(),
            model: None,
        };
        let more = self.also.len();
        let more = (self.drafts(cx) && more > 0).then(|| div().text_size(px(12.)).child(format!("+{more}")));
        let trigger = div()
            .id("pick-agent")
            .role(gpui::accesskit::Role::Button)
            .aria_label(name.clone())
            .tooltip(tip(name))
            .tab_index(0)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(3.))
            .h(px(30.))
            .px(px(6.))
            .rounded(px(15.))
            .cursor_pointer()
            .text_color(t.muted)
            .hover(move |s| s.bg(t.hover))
            .focus_visible(move |s| s.bg(t.active))
            .when(!now.id.is_empty(), |s| s.child(agent_marks(&[hand], cx)))
            .when(now.id.is_empty(), |s| s.child(icon(Icon::Alert, 15., t.bad)))
            .children(more)
            .when(now.access == Access::Full, |s| {
                let name = div()
                    .whitespace_nowrap()
                    .text_size(px(FULL))
                    .font_weight(FontWeight::MEDIUM);
                s.child(icon(Icon::Unlock, 13., t.fg)).when(words, |s| {
                    s.child(name.text_color(t.fg).child(access_name(Access::Full)))
                })
            })
            .child(icon(Icon::Down, 11., t.faint))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(AGENT, cx)));
        let open = [AGENT].into_iter().chain(DEEPER).find(|which| self.menu(which, cx));
        let body = open.map(|which| {
            let body = self.agent_body(which, &now, cx);
            popover(which, Side::AboveRight, body, self.closer(which), cx)
        });
        div().relative().flex_none().child(trigger).children(body)
    }

    fn agent_body(&self, which: &str, now: &Now, cx: &Context<Self>) -> Div {
        match which {
            "model" => self.model_menu(cx),
            "effort" => Self::effort_menu(&now.agent.efforts, now.effort.as_ref(), cx),
            "mode" => self.mode_menu(cx),
            "access" => Self::access_menu(now.access, cx),
            ALSO => self.also_menu(now, cx),
            _ => self.agent_menu(now, cx),
        }
    }

    pub(super) fn deeper(width: f32, title: &'static str, cx: &Context<Self>) -> Div {
        let back = item("agent-back", Some(Icon::Back), title, false, cx);
        menu(width, cx)
            .child(back.on_click(cx.listener(|this, _, _, cx| this.toggle_menu(AGENT, cx))))
            .child(div().py(px(4.)).child(rule(cx)))
    }

    fn step(which: &'static str, glyph: Icon, name: String, value: String, cx: &Context<Self>) -> Stateful<Div> {
        let t = Theme::of(cx);
        let value = Some(value).filter(|value| !value.is_empty());
        let value = value.map(|value| {
            div()
                .flex_none()
                .max_w(px(170.))
                .truncate()
                .text_color(t.muted)
                .child(value)
        });
        item(which, Some(glyph), name, false, cx)
            .children(value)
            .child(icon(Icon::Right, 11., t.faint))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(which, cx)))
    }

    fn agent_menu(&self, now: &Now, cx: &Context<Self>) -> Div {
        let (modes, picked) = self.offered(cx);
        let mode = modes.iter().find(|m| Some(&m.id) == picked.as_ref());
        let mode = mode.map_or_else(|| "By the access".to_owned(), |m| m.name.clone());
        let effort = now.effort.clone().filter(|e| e != "default");
        let effort = effort.unwrap_or_else(|| "Default effort".into());
        let access = if now.access == Access::Full {
            Icon::Unlock
        } else {
            Icon::Lock
        };
        let also = match self.also.len() {
            0 => "Also ask other models".to_owned(),
            n => format!("Also asks {n} more"),
        };
        let step = |which, glyph, name: &str, value| Self::step(which, glyph, name.to_owned(), value, cx);
        menu(310., cx)
            .child(step("model", Icon::Spark, "Model", Self::called(now)))
            .when(!now.agent.efforts.is_empty(), |s| {
                s.child(step("effort", Icon::Chart, "Effort", effort))
            })
            .when(modes.len() > 1, |s| s.child(step("mode", Icon::Flow, "Mode", mode)))
            .child(step("access", access, "Access", access_name(now.access).into()))
            .when(self.can_ask_more(cx), |s| {
                s.child(step(ALSO, Icon::Person, &also, String::new()))
            })
            .child(div().py(px(4.)).child(rule(cx)))
            .child(menu_label(SIGNS, cx))
    }

    fn also_menu(&self, now: &Now, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let mut rows: Vec<AnyElement> = Vec::new();
        let main = Picked {
            agent: now.id.clone(),
            model: now.model.clone(),
        };
        for agent in self.here.read(cx).snap.agents.iter().filter(|a| a.installed) {
            rows.push(menu_label(fmt::agent_name(&agent.id), cx).into_any_element());
            let own = agent.models.iter().map(|m| (Some(m.id.clone()), m.name.clone()));
            for (model, name) in [(None, "Default model".to_owned())].into_iter().chain(own) {
                let key = format!("also-{}-{}", agent.id, model.as_deref().unwrap_or_default());
                let picked = Picked {
                    agent: agent.id.clone(),
                    model,
                };
                let first = picked == main;
                let on = first || self.also.contains(&picked);
                let row = item(key, None, name, false, cx)
                    .when(on, |s| s.child(icon(Icon::Check, 13., t.primary)))
                    .when(first, |s| s.opacity(0.5))
                    .when(!first, |s| {
                        s.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_also(picked.clone(), cx)))
                    });
                rows.push(row.into_any_element());
            }
        }
        let list = div()
            .id("also-models")
            .flex()
            .flex_col()
            .max_h(px(380.))
            .overflow_y_scroll()
            .children(rows);
        Self::deeper(300., "Also ask", cx)
            .child(list)
            .child(menu_label("Each gets the prompt in its own thread and worktree", cx))
    }
}
