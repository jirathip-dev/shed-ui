use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, TitlebarOptions, Window, WindowBounds, WindowOptions, point, px, size,
};

use super::workspace::Workspace;
use crate::base::apart::{Apart, arrange, main_window, own_window};
use crate::base::here::{News, View, Wish};
use crate::base::part::Asks;
use crate::base::prefs::Saved;

pub(crate) const SEEN: bool = !cfg!(feature = "shots");

fn options(title: String, wide: f32, high: f32, cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(wide), px(high)),
            cx,
        ))),
        window_min_size: Some(size(px(640.), px(480.))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(18.), px(18.))),
        }),
        show: SEEN,
        focus: SEEN,
        ..WindowOptions::default()
    }
}

pub(crate) fn open_main(cx: &mut App) {
    let options = options("shed-ui".into(), 1_280., 820., cx);
    cx.open_window(options, |window, cx| {
        let own = window.window_handle();
        arrange(|apart| apart.main = Some(own), cx);
        cx.new(|cx| Workspace::new(None, window, cx))
    })
    .detach();
}

fn open_alone(thread: String, title: String, cx: &mut App) {
    let options = options(title, 900., 820., cx);
    cx.open_window(options, |window, cx| {
        let (own, id) = (window.window_handle(), thread.clone());
        arrange(|apart| apart.alone.insert(id, own), cx);
        cx.new(|cx| Workspace::new(Some(thread), window, cx))
    })
    .detach();
}

fn within(
    window: Option<AnyWindowHandle>,
    cx: &mut App,
    run: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>),
) {
    if let Some(window) = window.and_then(|w| w.downcast::<Workspace>()) {
        window.update(cx, run).ok();
    }
}

pub(crate) fn show_in(window: Option<AnyWindowHandle>, view: View, cx: &mut App) {
    within(window, cx, |this, window, cx| {
        window.activate_window();
        this.show(view, cx);
    });
}

pub(crate) fn into(window: AnyWindowHandle, view: View, news: News, cx: &mut App) {
    within(Some(window), cx, |this, window, cx| {
        window.activate_window();
        this.wish(Wish::Into(view, news), cx);
    });
}

pub(crate) fn tell_in(window: AnyWindowHandle, news: News, cx: &mut App) {
    within(Some(window), cx, |this, window, cx| {
        window.activate_window();
        this.tell_all(news, cx);
    });
}

pub(crate) fn tidy_windows(cx: &App) {
    cx.on_window_closed(|cx, id| {
        let gone = |w: &AnyWindowHandle| w.window_id() == id;
        if main_window(cx).as_ref().is_some_and(gone) {
            let left = arrange(std::mem::take, cx).alone;
            for window in left.into_values() {
                within(Some(window), cx, |this, window, cx| this.close(window, cx));
            }
        } else {
            arrange(|apart| apart.alone.retain(|_, w| !gone(w)), cx);
        }
    })
    .detach();
}

impl Workspace {
    pub(super) fn listen(window: &Window, cx: &mut Context<Self>) -> [gpui::Subscription; 2] {
        let arranged = cx.observe_global::<Apart>(|this, cx| this.here.update(cx, |_, cx| cx.notify()));
        let saved = cx.observe_global_in::<Saved>(window, |this, window, cx| {
            let Some(prefs) = cx.try_global::<Saved>().map(|saved| saved.prefs.clone()) else {
                return;
            };
            this.tell_trouble(window, cx);
            let dragged = this.dragged.filter(|_| cx.has_active_drag());
            let prefs = this.here.read(cx).prefs.taking(&prefs, dragged);
            if this.here.read(cx).prefs != prefs {
                this.here.update(cx, |here, _| here.prefs = prefs);
                this.spread(&News::Prefs, window, cx);
                cx.notify();
            }
        });
        cx.defer_in(window, |this, window, cx| this.tell_trouble(window, cx));
        [arranged, saved]
    }

    fn tell_trouble(&mut self, window: &Window, cx: &mut Context<Self>) {
        let new = cx.try_global::<Saved>().is_some_and(|s| s.trouble.is_some() && !s.told);
        if !new || main_window(cx) != Some(window.window_handle()) {
            return;
        }
        if let Some(why) = cx.global_mut::<Saved>().tell() {
            let text = format!("Your settings are not on the disk yet, the next change tries again: {why}");
            self.say(text, true, false, cx);
        }
    }

    pub(super) fn elsewhere(&self, view: &View, cx: &App) -> Option<AnyWindowHandle> {
        let alone = self.here.read(cx).alone.as_deref();
        match view {
            View::Thread(id) if alone == Some(id) => None,
            View::Thread(id) if own_window(id, cx).is_some() => own_window(id, cx),
            _ if alone.is_some() => main_window(cx),
            _ => None,
        }
    }

    pub(super) fn part(&mut self, thread: &str, window: &mut Window, cx: &mut Context<Self>) {
        let thread = thread.to_owned();
        if self.here.read(cx).alone.as_ref() == Some(&thread) {
            self.close(window, cx);
            cx.defer(move |cx| {
                arrange(|apart| apart.alone.remove(&thread), cx);
                show_in(main_window(cx), View::Thread(thread), cx);
            });
        } else if let Some(own) = own_window(&thread, cx) {
            cx.defer(move |cx| within(Some(own), cx, |this, window, cx| this.part(&thread, window, cx)));
        } else {
            let here = self.here.read(cx);
            let Some(known) = here.snap.threads.iter().find(|t| t.id == thread) else {
                return;
            };
            let title = known.title.clone();
            if here.thread_id() == Some(&thread) {
                let apart = |view: &View| matches!(view, View::Thread(id) if own_window(id, cx).is_some());
                let behind = Some(here.behind()).filter(|view| !apart(view));
                let view = behind.unwrap_or_else(|| here.new_thread());
                self.enter(view, window, cx);
            }
            cx.defer(move |cx| open_alone(thread, title, cx));
        }
    }

    pub(super) fn closing(cx: &Context<Self>) -> impl Fn(&mut Window, &mut App) -> bool + use<> {
        let this = cx.weak_entity();
        move |window, cx| {
            this.update(cx, |this, cx| this.spread(&News::Leaving, window, cx)).ok();
            true
        }
    }

    pub(super) fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.spread(&News::Leaving, window, cx);
        window.remove_window();
    }
}
