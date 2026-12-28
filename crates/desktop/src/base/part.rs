use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Action, AnyElement, App, Context, Div, Entity, ListState, Window};
use serde::Serialize;
use shed_ui_core::{Applet, Board, Command, Reply, Sketch};

use crate::base::apart::own_window;
use crate::base::here::{Dialog, Here, News, View, Wish};
use crate::base::prefs::{Prefs, Saved};

/// A page shown inside a thread.
#[derive(Clone)]
pub enum Drawn {
    Sketch(Sketch),
    Applet(Applet),
}

/// A place in the window that a feature can fill.
pub enum Slot {
    Main,
    Sidebar,
    SidebarFoot,
    Panel(&'static str),
    Page(String),
    Prompt,
    AbovePrompt,
    PromptTop,
    PromptTool,
    Message(u64, String),
    Drawn(u64, Drawn, Option<ListState>),
    Board(String, Board, String),
    Details,
    Over,
}

/// Asking the service and the window for things.
pub trait Asks: Sized + 'static {
    fn here(&self) -> &Entity<Here>;

    fn wish(&self, wish: Wish, cx: &mut App) {
        self.here().update(cx, |_, cx| cx.emit(wish));
    }

    fn tell_all(&self, news: News, cx: &mut App) {
        self.wish(Wish::Tell(news), cx);
    }

    fn show(&self, view: View, cx: &mut App) {
        self.wish(Wish::Show(view), cx);
    }

    fn go(&self, place: impl Into<String>, cx: &mut App) {
        self.show(View::Page(place.into()), cx);
    }

    fn notice(&self, text: impl Into<String>, bad: bool, cx: &mut App) {
        self.wish(Wish::Notice(text.into(), bad), cx);
    }

    fn thread_id(&self, cx: &App) -> Option<String> {
        self.here().read(cx).thread_id().map(str::to_owned)
    }

    fn place(&self, cx: &App) -> Option<String> {
        self.here().read(cx).place()
    }

    fn minds(&self, thread: &str, cx: &App) -> bool {
        match &self.here().read(cx).alone {
            Some(own) => own == thread,
            None => own_window(thread, cx).is_none(),
        }
    }

    fn writes(&self, cx: &App) -> bool {
        self.here().read(cx).writes()
    }

    fn on_page(&self, cx: &App) -> bool {
        self.here().read(cx).page_place().is_some()
    }

    fn menu(&self, id: &str, cx: &App) -> bool {
        self.here().read(cx).menu(id)
    }

    fn toggle_menu(&self, id: impl Into<String>, cx: &mut App) {
        self.here().update(cx, |here, cx| here.toggle_menu(id.into(), cx));
    }

    fn no_menu(&self, cx: &mut App) {
        self.here().update(cx, |here, cx| {
            here.no_menu();
            cx.notify();
        });
    }

    fn closer(&self, id: &str) -> impl Fn(&mut Window, &mut App) + use<Self> + 'static {
        let (here, id) = (self.here().clone(), id.to_owned());
        move |_, cx| here.update(cx, |here, cx| here.close_menu(&id, cx))
    }

    fn set_prefs(&self, change: impl FnOnce(&mut Prefs), cx: &mut App) {
        self.here().update(cx, |here, cx| {
            here.prefs = here.prefs.newest(cx.try_global::<Saved>().map(|saved| &saved.prefs));
            change(&mut here.prefs);
            here.prefs.save(cx);
            cx.notify();
        });
    }

    fn remember(&self, id: &str, own: &impl Serialize, cx: &mut App) {
        self.set_prefs(|p| p.keep(id, own), cx);
    }

    fn ask(
        &self,
        command: impl Into<Command>,
        window: &Window,
        cx: &Context<Self>,
        then: impl FnOnce(&mut Self, Reply, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.ask_or(command, window, cx, then, |this, why, _, cx| this.notice(why, true, cx));
    }

    fn ask_or(
        &self,
        command: impl Into<Command>,
        window: &Window,
        cx: &Context<Self>,
        then: impl FnOnce(&mut Self, Reply, &mut Window, &mut Context<Self>) + 'static,
        fail: impl FnOnce(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let session = self.here().read(cx).session.clone();
        let (here, command) = (self.here().clone(), command.into());
        let work = cx.background_executor().spawn(async move {
            let session = session.ok_or("The service is not running yet")?;
            session.call(command).map_err(|e| e.to_string())
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let lost = result.as_ref().err().cloned();
            let told = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(reply) => then(this, reply, window, cx),
                    Err(why) => fail(this, why, window, cx),
                }
                cx.notify();
            });
            if let (Err(_), Some(why)) = (told, lost) {
                here.update(cx, |_, cx| cx.emit(Wish::Notice(why, true)));
            }
        })
        .detach();
    }

    fn ask_safely(
        &self,
        command: impl Into<Command>,
        window: &Window,
        cx: &Context<Self>,
        then: impl FnOnce(&mut Self, Result<Reply, String>, &mut Window, &mut Context<Self>) + 'static,
        gone: impl FnOnce(Result<Reply, String>, &mut App) + 'static,
    ) {
        let session = self.here().read(cx).session.clone();
        let (own, command) = (window.window_handle(), command.into());
        let work = cx.background_executor().spawn(async move {
            let session = session.ok_or("The service is not running yet")?;
            session.call(command).map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let mut waits = Some((work.await, then));
            let told = own.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    if let Some((result, then)) = waits.take() {
                        then(this, result, window, cx);
                        cx.notify();
                    }
                })
            });
            drop(told);
            if let Some((result, _)) = waits {
                cx.update(|cx| gone(result, cx));
            }
        })
        .detach();
    }

    fn tell(&self, command: impl Into<Command>, window: &Window, cx: &Context<Self>) {
        self.ask(command, window, cx, |_, _, _, _| ());
    }
}

/// One feature of the window: an entity with its own state.
pub trait Part: Asks {
    const PANEL: &'static str = "";

    fn new(here: Entity<Here>, window: &mut Window, cx: &mut Context<Self>) -> Self;

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Panel(id) if *id == Self::PANEL)
    }

    fn slot(&mut self, _: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(self.panel(window, cx))
    }

    fn panel(&mut self, _: &mut Window, _: &mut Context<Self>) -> AnyElement {
        gpui::Empty.into_any_element()
    }

    fn hear(&mut self, _: &News, _: &mut Window, _: &mut Context<Self>) {}

    fn actions(_: &Entity<Self>, root: Div) -> Div {
        root
    }
}

/// A [`Part`] whose kind the window does not know.
pub trait Fitted {
    fn hear(&self, news: &News, window: &mut Window, cx: &mut App);
    fn slot(&self, slot: &Slot, window: &mut Window, cx: &mut App) -> Option<AnyElement>;
    fn actions(&self, root: Div) -> Div;
}

impl<T: Part> Fitted for Entity<T> {
    fn hear(&self, news: &News, window: &mut Window, cx: &mut App) {
        self.update(cx, |part, cx| part.hear(news, window, cx));
    }

    fn slot(&self, slot: &Slot, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        if !T::fills(slot) {
            return None;
        }
        self.update(cx, |part, cx| part.slot(slot, window, cx))
    }

    fn actions(&self, root: Div) -> Div {
        T::actions(self, root)
    }
}

/// Start a feature.
pub fn open<T: Part>(here: &Entity<Here>, window: &mut Window, cx: &mut App) -> Rc<dyn Fitted> {
    Rc::new(cx.new(|cx| T::new(here.clone(), window, cx)))
}

/// What the features put in a slot.
pub fn fill(here: &Entity<Here>, slot: &Slot, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let parts = Rc::clone(&here.read(cx).parts);
    parts.iter().filter_map(|part| part.slot(slot, window, cx)).collect()
}

/// Call `run` on the feature when a key asks for `A`.
pub fn on<T: 'static, A: Action>(
    root: Div,
    part: &Entity<T>,
    run: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> Div {
    let part = part.clone();
    root.on_action(move |_: &A, window, cx| part.update(cx, |part, cx| run(part, window, cx)))
}

pub(crate) fn cover<T: Render>(
    here: &Entity<Here>,
    width: f32,
    view: &Entity<T>,
    focus: Option<gpui::FocusHandle>,
    cx: &mut App,
) {
    let view = view.clone().into();
    here.update(cx, |_, cx| cx.emit(Wish::Open(Dialog { width, view, focus })));
}
