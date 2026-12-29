use gpui::{App, Context, Window};
use shed_ui_core::call::{Picked, StartThread};
use shed_ui_core::fleet::HERE;
use shed_ui_core::{Named, Reply, ThreadCall, keys};

use super::Composer;
use super::attach::Attached;
use super::desk::{came_back, uploaded};
use crate::base::here::{News, View};
use crate::base::paper::leaves;
use crate::base::part::Asks;

#[derive(Clone)]
struct Unsent {
    key: String,
    text: String,
    files: Vec<Attached>,
}

impl Unsent {
    fn leaves(&self, cx: &mut App) -> String {
        let holds = !keys::within(&self.text).is_empty();
        leaves(&self.key, &self.text, uploaded(self.files.clone()), holds, cx)
    }

    fn refused(self, why: String, cx: &mut App) {
        came_back(&self.key, (self.text, self.files), Some(why), cx);
    }
}

impl Composer {
    fn beginning(&self, project: Option<String>, unsent: &Unsent, cx: &App) -> Option<StartThread> {
        let choice = self.here.read(cx).choice.clone();
        Some(StartThread {
            repos: self.repos.clone(),
            text: unsent.text.clone(),
            agent: choice.agent?,
            model: choice.model,
            effort: choice.effort,
            access: choice.access,
            mode: self.offered(cx).1,
            worktree: choice.worktree && project.is_some(),
            project,
            base: self.base.clone(),
            files: unsent.files.iter().filter_map(|a| a.upload.clone()).collect(),
            beside: None,
            group: self.joining.clone(),
            also: self.also.clone(),
            on: self.goal(cx),
        })
    }

    pub(super) fn choose_again(&mut self, start: StartThread, cx: &mut Context<Self>) {
        self.here.update(cx, |here, _| here.choice = start.choices());
        self.moded = start.mode.map(|mode| (start.agent, mode));
        self.on = Some(start.on.unwrap_or_else(|| HERE.to_owned()));
        (self.base, self.repos) = (start.base, start.repos);
        (self.joining, self.also) = (start.group, start.also);
    }

    pub(super) fn offered(&self, cx: &App) -> (Vec<Named>, Option<String>) {
        let here = self.here.read(cx);
        if let Some(open) = &here.open {
            return (open.modes.clone(), open.mode.clone());
        }
        let agent = here
            .snap
            .agents
            .iter()
            .find(|a| Some(&a.id) == here.choice.agent.as_ref());
        let modes = agent.map_or_default(|a| a.modes.clone());
        let picked = self
            .moded
            .as_ref()
            .filter(|(of, _)| Some(of) == here.choice.agent.as_ref());
        let picked = picked.map(|(_, mode)| mode.clone());
        let known = picked.filter(|p| modes.iter().any(|m| m.id == *p));
        (modes, known)
    }

    pub(super) fn send(&mut self, other: bool, window: &Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().trim().to_owned();
        if text.is_empty() && self.attached.is_empty() || !self.writes(cx) || self.command(&text, cx) {
            return;
        }
        if let Some(why) = self.unready() {
            self.notice(why, true, cx);
            return;
        }
        let unsent = Unsent {
            key: self.held.clone().unwrap_or_default(),
            text,
            files: self.attached.clone(),
        };
        let gone = match self.here.read(cx).view().clone() {
            View::Thread(thread) => {
                self.send_to(thread, unsent, other, window, cx);
                true
            }
            View::Draft(project) => self.start(project, unsent, other, window, cx),
            View::Home | View::Page(_) => false,
        };
        if gone {
            self.attached.clear();
            self.field.update(cx, |c, cx| c.set("", cx));
        }
    }

    fn send_to(&self, thread: String, unsent: Unsent, other: bool, window: &Window, cx: &mut Context<Self>) {
        let on = other && !self.busy(cx) && !self.paused(cx);
        let call = ThreadCall::Send {
            thread,
            text: unsent.text.clone(),
            files: unsent.files.iter().filter_map(|a| a.upload.clone()).collect(),
            now: self.steers(other),
        };
        self.tell_all(News::Sent, cx);
        let gone = unsent.clone();
        let then = |_: &mut Self, result: Result<Option<Reply>, String>, _: &mut Window, cx: &mut Context<Self>| {
            if let Err(why) = result {
                unsent.refused(why, cx);
            }
        };
        let sending = (gone.leaves(cx), call.into());
        self.send_safely(sending, window, cx, then, |result, cx| {
            if let Err(why) = result {
                gone.refused(why, cx);
            }
        });
        if on {
            self.tell_all(News::Next, cx);
        }
    }

    fn start(
        &mut self,
        project: Option<String>,
        unsent: Unsent,
        behind: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(start) = self.beginning(project, &unsent, cx) else {
            self.notice("Install an agent first, under Settings, Agents and accounts", true, cx);
            return false;
        };
        if std::mem::replace(&mut self.starting, true) {
            return false;
        }
        let gone = unsent.clone();
        let then = move |this: &mut Self, result, _: &mut Window, cx: &mut Context<Self>| {
            this.starting = false;
            let (view, said) = match result {
                Ok(None) => return this.also.clear(),
                Ok(Some(Reply::Thread { thread })) => (Some(View::Thread(thread.id)), None),
                Ok(Some(Reply::Outcome { outcome })) => (outcome.place.map(View::Page), outcome.text),
                Ok(Some(_)) => (None, None),
                Err(why) => return unsent.refused(why, cx),
            };
            if behind {
                this.also.clear();
                let said = said.unwrap_or_else(|| "Started".into());
                this.notice(format!("{said}. This is the next one"), false, cx);
            } else if let Some(view) = view {
                this.show(view, cx);
            }
        };
        let sending = (gone.leaves(cx), ThreadCall::Start(start).into());
        self.send_safely(sending, window, cx, then, |result, cx| {
            if let Err(why) = result {
                gone.refused(why, cx);
            }
        });
        true
    }

    pub(super) fn pick_also(&mut self, picked: Picked, cx: &mut Context<Self>) {
        if self.branches.is_empty() {
            self.notice("Several models need a project with git, one worktree each", true, cx);
            return;
        }
        let choice = &self.here.read(cx).choice;
        let main = choice.agent.as_ref() == Some(&picked.agent) && choice.model == picked.model;
        if main {
            if !self.also.is_empty() {
                let next = self.also.remove(0);
                self.pick(
                    |choice| (choice.agent, choice.model) = (Some(next.agent), next.model),
                    cx,
                );
            }
        } else if self.also.contains(&picked) {
            self.also.retain(|p| *p != picked);
        } else {
            self.also.push(picked);
        }
        cx.notify();
    }
}
