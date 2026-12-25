use gpui::{App, Context, Window};
use shed_ui_core::call::{Picked, StartThread};
use shed_ui_core::{Named, Reply, ThreadCall};

use super::attach::Attached;
use super::recall::Stashed;
use super::{Composer, Drafts, ID};
use crate::base::here::{News, View};
use crate::base::part::Asks;

struct Unsent {
    key: String,
    text: String,
    files: Vec<Attached>,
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
        if text.is_empty() && self.attached.is_empty() || self.on_page(cx) || self.command(&text, cx) {
            return;
        }
        if self.attached.iter().any(|a| a.upload.is_none()) {
            self.notice("Wait until the attachments are ready", true, cx);
            return;
        }
        let unsent = Unsent {
            key: self.draft_key(cx),
            text,
            files: self.attached.clone(),
        };
        let gone = match self.here.read(cx).view.clone() {
            View::Thread(thread) => {
                self.send_to(thread, unsent, other, window, cx);
                true
            }
            View::Draft(project) => self.start(project, unsent, other, window, cx),
            View::Page(_) => false,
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
        let back = |this: &mut Self, why, _: &mut Window, cx: &mut Context<Self>| this.give_back(unsent, why, cx);
        self.ask_or(call, window, cx, |_, _, _, _| (), back);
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
            self.notice("Install an agent first, under Settings, Agents", true, cx);
            return false;
        };
        if std::mem::replace(&mut self.starting, true) {
            return false;
        }
        let go = move |this: &mut Self, reply, _: &mut Window, cx: &mut Context<Self>| {
            this.starting = false;
            let (view, said) = match reply {
                Reply::Thread { thread } => (Some(View::Thread(thread.id)), None),
                Reply::Outcome { outcome } => (outcome.place.map(View::Page), outcome.text),
                _ => (None, None),
            };
            if behind {
                this.also.clear();
                let said = said.unwrap_or_else(|| "Started".into());
                this.notice(format!("{said}. This is the next one"), false, cx);
            } else if let Some(view) = view {
                this.show(view, cx);
            }
        };
        let back = |this: &mut Self, why, _: &mut Window, cx: &mut Context<Self>| {
            this.starting = false;
            this.give_back(unsent, why, cx);
        };
        self.ask_or(ThreadCall::Start(start), window, cx, go, back);
        true
    }

    fn give_back(&mut self, unsent: Unsent, why: String, cx: &mut Context<Self>) {
        self.notice(why, true, cx);
        let here = self.draft_key(cx) == unsent.key;
        if here && self.field.read(cx).text().is_empty() && self.attached.is_empty() {
            self.attached = unsent.files;
            self.field.update(cx, |c, cx| c.set(unsent.text, cx));
        } else if !here && !cx.default_global::<Drafts>().0.contains_key(&unsent.key) {
            cx.default_global::<Drafts>()
                .0
                .insert(unsent.key, (unsent.text, unsent.files));
        } else {
            let files = unsent.files.into_iter().filter_map(|a| Some((a.name, a.upload?)));
            let kept = Stashed {
                text: unsent.text,
                files: files.collect(),
            };
            self.own.stash.insert(0, kept);
            self.remember(ID, &self.own, cx);
            self.notice(
                "The prompt that did not go out is put aside. ⌘S brings it back.",
                false,
                cx,
            );
        }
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
