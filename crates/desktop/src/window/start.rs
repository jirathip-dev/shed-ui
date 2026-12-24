use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Application, Bounds, Menu, MenuItem, OsAction, TitlebarOptions, WindowBounds, WindowOptions, point, px, size,
};
use gpui_platform_macos::MacPlatform;

use super::workspace::Workspace;
use crate::base::feature::{Item, Key, keys};
use crate::base::here::View;
use crate::base::keys::{self as shortcuts, CloseWindow, Dismiss, Quit};
use crate::base::part::Asks;
use crate::base::prefs::Prefs;
use crate::features::FEATURES;

const SEEN: bool = !cfg!(feature = "shots");

fn entries(menu: &str) -> Vec<MenuItem> {
    let all = keys(FEATURES).into_iter();
    let mut all: Vec<(&Key, Item)> = all
        .filter_map(|k| Some((k, k.item.filter(|i| i.menu == menu)?)))
        .collect();
    all.sort_by_key(|(_, item)| item.rank);
    let mut group = None;
    let mut out = Vec::new();
    for (key, item) in all {
        if group.replace(item.rank / 10).is_some_and(|g| g != item.rank / 10) {
            out.push(MenuItem::separator());
        }
        out.push(MenuItem::Action {
            name: item.name.into(),
            action: (key.action)(),
            os_action: None,
            checked: false,
            disabled: false,
        });
    }
    out
}

fn menus(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    let ended = |menu: &'static str, name: &'static str, action: MenuItem| {
        let mut items = entries(name);
        items.extend([MenuItem::separator(), action]);
        Menu::new(menu).items(items)
    };
    cx.set_menus([
        ended("shed-ui", "shed-ui", MenuItem::action("Quit shed-ui", Quit)),
        ended("File", "File", MenuItem::action("Close Window", CloseWindow)),
        Menu::new("Edit").items([
            MenuItem::os_action("Cut", Dismiss, OsAction::Cut),
            MenuItem::os_action("Copy", Dismiss, OsAction::Copy),
            MenuItem::os_action("Paste", Dismiss, OsAction::Paste),
        ]),
        Menu::new("View").items(entries("View")),
    ]);
}

fn open(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1_280.), px(820.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(640.), px(480.))),
        titlebar: Some(TitlebarOptions {
            title: Some("shed-ui".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(18.), px(18.))),
        }),
        show: SEEN,
        focus: SEEN,
        ..WindowOptions::default()
    };
    cx.open_window(options, |window, cx| cx.new(|cx| Workspace::new(window, cx)))
        .detach();
}

fn listen(cx: &App) {
    cx.on_system_notification_response(|response, cx| {
        cx.activate(true);
        let window = cx
            .windows()
            .first()
            .and_then(gpui::AnyWindowHandle::downcast::<Workspace>);
        if let Some(window) = window {
            let id = response.tag.to_string();
            window
                .update(cx, |this, window, cx| {
                    window.activate_window();
                    if this.here.read(cx).snap.threads.iter().any(|x| x.id == id) {
                        this.show(View::Thread(id), cx);
                    }
                })
                .ok();
        }
    });
}

/// Run the app until it quits.
pub fn run() {
    let app = Application::with_platform(Rc::new(MacPlatform::new(false)));
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open(cx);
        }
    });
    app.run(|cx: &mut App| {
        shed_ui_kit::init(cx);
        shortcuts::bind(FEATURES, &Prefs::load().keys, cx);
        menus(cx);
        listen(cx);
        open(cx);
        if SEEN {
            cx.activate(true);
        }
    });
}
