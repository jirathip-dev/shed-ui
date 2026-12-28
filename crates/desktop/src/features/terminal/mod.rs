mod screen;
mod scripts;
mod view;

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::{Arc, mpsc};

use gpui::prelude::*;
use gpui::{
    AnyElement, ClipboardEntry, ClipboardItem, Context, Div, Entity, FocusHandle, KeyDownEvent, ScrollEvent,
    ScrollStrategy, SharedString, UniformListScrollHandle, Window, actions, font, px,
};
use shed_ui_client::{Link, Session};
use shed_ui_core::{Reply, Screen, TerminalCall};
use shed_ui_kit::{Icon, MONO, selected};

use crate::base::feature::{Feature, Key, Panel};
use crate::base::here::{Here, News, Wish};
use crate::base::part::{Asks, Part, on, open};
use screen::{Press, press};
use scripts::{Script1, Script2, Script3, Script4, Script5};

const ID: &str = "terminal";
const SIZE: f32 = 12.;
const LINE: f32 = 17.;
const MOST: usize = 4;

actions!(terminal, [ToggleTerminal, SplitTerminal]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<ToggleTerminal>("terminal", "Terminal", "cmd-j", 7)
            .item("View", 23, "Terminal")
            .everywhere::<ToggleTerminal>(),
        Key::new::<SplitTerminal>("split", "Split the terminal", "cmd-\\", 8),
        Key::new::<Script1>("script-1", "Run the first script", "cmd-alt-1", 73),
        Key::new::<Script2>("script-2", "Run the second script", "cmd-alt-2", 74),
        Key::new::<Script3>("script-3", "Run the third script", "cmd-alt-3", 75),
        Key::new::<Script4>("script-4", "Run the fourth script", "cmd-alt-4", 76),
        Key::new::<Script5>("script-5", "Run the fifth script", "cmd-alt-5", 77),
    ],
    panel: Some(Panel {
        id: ID,
        name: "Terminal",
        tip: "Terminal (⌘J)",
        icon: Icon::Terminal,
        rank: 3,
        needs_thread: true,
        needs_git: false,
        tab: true,
    }),
    ..Feature::new(open::<Terminal>)
};

struct Past {
    lines: Rc<[SharedString]>,
    scroll: UniformListScrollHandle,
}

struct Shell {
    past: Option<Past>,
    name: Option<String>,
    screen: Option<Screen>,
    asked: (u16, u16),
    focus: FocusHandle,
}

impl Shell {
    fn new(cx: &gpui::App) -> Self {
        Self {
            past: None,
            name: None,
            screen: None,
            asked: (0, 0),
            focus: cx.focus_handle(),
        }
    }
}

/// The terminal panel: one shell, or a few above each other.
pub struct Terminal {
    here: Entity<Here>,
    typing: Option<mpsc::Sender<TerminalCall>>,
    shells: Vec<Shell>,
    at: usize,
    opening: bool,
}

impl Asks for Terminal {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Terminal {
    const PANEL: &'static str = ID;

    fn new(here: Entity<Here>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            here,
            typing: None,
            shells: vec![Shell::new(cx)],
            at: 0,
            opening: false,
        }
    }

    fn panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.pane(window, cx).into_any_element()
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => {
                self.look_at(BTreeSet::new(), cx);
                (self.shells, self.at, self.opening) = (vec![Shell::new(cx)], 0, false);
            }
            News::Shown(ID) => self.enter(window, cx),
            News::Run(name) => self.run(name, window, cx),
            News::Synced(synced) => {
                let session = self.here.read(cx).session.clone();
                if synced.relinked {
                    self.typing = session.clone().map(typist);
                }
                if let Some(session) = session {
                    self.take(&session);
                }
                self.watch(cx);
            }
            News::Shown(_) | News::Prompt => self.watch(cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, ToggleTerminal>(root, this, |this, _, cx| this.wish(Wish::Panel(ID), cx));
        let root = on::<_, SplitTerminal>(root, this, Self::split);
        scripts::actions(root, this)
    }
}

impl Terminal {
    fn take(&mut self, session: &Session) {
        let store = session.store();
        for shell in &mut self.shells {
            let new = shell.name.as_ref().and_then(|name| store.screens.get(name));
            if shell.screen.as_ref() != new {
                shell.screen = new.cloned();
            }
        }
    }

    fn names(&self, cx: &gpui::App) -> Vec<String> {
        let here = self.here.read(cx);
        let Some(open) = &here.open else {
            return Vec::new();
        };
        let store = here.session.as_ref().map(|s| s.store());
        let fresh = store.as_ref().and_then(|s| s.details.get(&open.thread.id));
        fresh.map_or_else(|| open.terminals.clone(), |d| d.terminals.clone())
    }

    fn shown(&self) -> Option<&Shell> {
        self.shells.get(self.at).or_else(|| self.shells.first())
    }

    fn name(&self) -> Option<&String> {
        self.shown()?.name.as_ref()
    }

    fn settle(&mut self, open: &[String]) {
        for shell in &mut self.shells {
            if shell.name.as_ref().is_some_and(|n| !open.contains(n)) {
                (shell.name, shell.screen, shell.asked) = (None, None, (0, 0));
                shell.past = None;
            }
        }
        while !self.opening
            && self.shells.len() > 1
            && let Some(empty) = self.shells.iter().position(|s| s.name.is_none())
        {
            self.shells.remove(empty);
        }
        self.at = self.at.min(self.shells.len().saturating_sub(1));
        let free = open
            .iter()
            .find(|n| self.shells.iter().all(|s| s.name.as_ref() != Some(n)));
        if let (Some(shell), Some(free)) = (self.shells.iter_mut().find(|s| s.name.is_none()), free) {
            shell.name = Some(free.clone());
        }
    }
}

fn typist(session: Arc<Session>) -> mpsc::Sender<TerminalCall> {
    let (send, receive) = mpsc::channel::<TerminalCall>();
    std::thread::spawn(move || {
        let mut held = None;
        while let Some(mut command) = held.take().or_else(|| receive.recv().ok()) {
            while let TerminalCall::Write { terminal, text } = &mut command {
                match receive.try_recv() {
                    Ok(TerminalCall::Write {
                        terminal: t,
                        text: more,
                    }) if t == *terminal => text.push_str(&more),
                    Ok(other) => {
                        held = Some(other);
                        break;
                    }
                    Err(_) => break,
                }
            }
            session.call(command).ok();
        }
    });
    send
}

impl Terminal {
    pub(super) fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.here.read(cx).open.is_none() {
            return;
        }
        self.settle(&self.names(cx));
        if self.name().is_none() {
            self.start(None, window, cx);
        }
        self.watch(cx);
        self.focus_shell(window, cx);
    }

    fn focus_shell(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shell) = self.shown() {
            window.focus(&shell.focus.clone(), cx);
        }
    }

    fn start(&mut self, script: Option<String>, window: &Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread_id(cx) else {
            return;
        };
        if std::mem::replace(&mut self.opening, true) {
            return;
        }
        let asked = thread.clone();
        let command = match script {
            Some(name) => TerminalCall::Run { thread, name },
            None => TerminalCall::Open { thread },
        };
        self.ask_or(
            command,
            window,
            cx,
            move |this, reply, window, cx| {
                this.opening = false;
                if let Reply::Terminal { terminal } = reply
                    && this.thread_id(cx).as_ref() == Some(&asked)
                {
                    this.bring(terminal, window, cx);
                }
            },
            |this, why, _, cx| {
                this.opening = false;
                this.notice(why, true, cx);
            },
        );
    }

    pub(super) fn split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.thread_id(cx).is_none() || self.opening || self.shells.len() >= MOST {
            return;
        }
        if self.here.read(cx).tab != Some(ID) {
            self.wish(Wish::Panel(ID), cx);
            return;
        }
        self.shells.push(Shell::new(cx));
        self.at = self.shells.len() - 1;
        self.start(None, window, cx);
        cx.notify();
    }

    fn bring(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.shells.iter().position(|s| s.name.as_ref() == Some(&name));
        if let Some(at) = here {
            self.at = at;
        } else if let Some(shell) = self.shells.get_mut(self.at) {
            (shell.name, shell.screen, shell.asked) = (Some(name), None, (0, 0));
            shell.past = None;
        }
        self.watch(cx);
        self.focus_shell(window, cx);
        cx.notify();
    }

    pub(super) fn watch(&mut self, cx: &Context<Self>) {
        let here = self.here.read(cx);
        let shown = here.tab == Some(ID);
        if shown && here.link == Link::Online && here.open.is_some() {
            self.settle(&self.names(cx));
        }
        let names = self.shells.iter().filter_map(|s| s.name.clone());
        self.look_at(if shown { names.collect() } else { BTreeSet::new() }, cx);
    }

    fn look_at(&self, names: BTreeSet<String>, cx: &gpui::App) {
        if let Some(session) = &self.here.read(cx).session {
            session.look(names);
        }
    }

    fn type_command(&self, make: impl FnOnce(String) -> TerminalCall) {
        if let (Some(name), Some(typing)) = (self.name(), &self.typing) {
            typing.send(make(name.clone())).ok();
        }
    }

    fn wheel(&mut self, at: usize, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        let by = f32::from(event.delta.pixel_delta(px(LINE)).y);
        let Some(shell) = self.shells.get_mut(at) else {
            return;
        };
        if let Some(past) = &shell.past {
            if by < 0. && past.scroll.is_scrolled_to_end() == Some(true) {
                shell.past = None;
                cx.notify();
            }
            return;
        }
        let Some(terminal) = shell.name.clone().filter(|_| by > 0.) else {
            return;
        };
        let asked = terminal.clone();
        self.ask(
            TerminalCall::Scrollback { terminal },
            window,
            cx,
            move |this, reply, _, cx| {
                let shell = this.shells.get_mut(at);
                let (Reply::Text { text }, Some(shell)) = (reply, shell) else {
                    return;
                };
                if shell.past.is_some() || shell.name.as_ref() != Some(&asked) {
                    return;
                }
                let lines: Rc<[SharedString]> = text.trim_end().lines().map(|l| l.to_owned().into()).collect();
                let shown = shell.screen.as_ref().map_or(0, |s| s.lines.len());
                if lines.len() > shown {
                    let scroll = UniformListScrollHandle::new();
                    scroll.scroll_to_item(lines.len().saturating_sub(4), ScrollStrategy::Bottom);
                    shell.past = Some(Past { lines, scroll });
                    cx.notify();
                }
            },
        );
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if key.modifiers.platform && key.key == "v" {
            let item = cx.read_from_clipboard();
            let text = item.iter().flat_map(ClipboardItem::entries).find_map(|e| match e {
                ClipboardEntry::String(s) => Some(s.text().clone()),
                _ => None,
            });
            if let Some(text) = text {
                self.type_command(|terminal| TerminalCall::Write { terminal, text });
            }
            cx.stop_propagation();
            return;
        }
        if key.modifiers.platform && key.key == "c" {
            if let Some(text) = selected(cx) {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            cx.stop_propagation();
            return;
        }
        let pressed = press(key);
        if pressed.is_some()
            && let Some(shell) = self.shells.get_mut(self.at)
        {
            shell.past = None;
            cx.notify();
        }
        match pressed {
            Some(Press::Text(text)) => self.type_command(|terminal| TerminalCall::Write { terminal, text }),
            Some(Press::Key(key)) => self.type_command(|terminal| TerminalCall::Press {
                terminal,
                keys: vec![key],
            }),
            None => return,
        }
        cx.stop_propagation();
    }

    fn fit(&mut self, panel: f32, window: &Window) {
        let id = window.text_system().resolve_font(&font(MONO));
        let Ok(cell) = window.text_system().ch_advance(id, px(SIZE)) else {
            return;
        };
        let whole = |v: f32| format!("{:.0}", v.floor().clamp(2., 400.)).parse::<u16>().unwrap_or(80);
        let cols = whole((panel - 28.) / f32::from(cell));
        let count = u16::try_from(self.shells.len()).map_or(1., f32::from).max(1.);
        let tall = f32::from(window.viewport_size().height) - 52. - 38.;
        let rows = whole((tall / count - 16.) / LINE);
        for shell in &mut self.shells {
            if let (Some(name), Some(typing)) = (&shell.name, &self.typing)
                && shell.asked != (rows, cols)
            {
                shell.asked = (rows, cols);
                let terminal = name.clone();
                typing.send(TerminalCall::Resize { terminal, rows, cols }).ok();
            }
        }
    }
}
