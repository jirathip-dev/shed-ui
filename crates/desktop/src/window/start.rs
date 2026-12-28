use std::rc::Rc;

use gpui::{App, Application, Menu, MenuItem, OsAction};
use gpui_platform_macos::MacPlatform;

use super::apart::{SEEN, open_main, show_in, tidy_windows};
use crate::base::apart::main_window;
use crate::base::feature::{Item, Key, keys};
use crate::base::here::View;
use crate::base::keys::{self as shortcuts, CloseWindow, Dismiss, Quit};
use crate::base::paper;
use crate::base::prefs::{Prefs, Saved};
use crate::features::FEATURES;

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

fn listen(cx: &App) {
    cx.on_app_quit(|cx| {
        if let Some(saved) = cx.try_global::<Saved>().cloned() {
            saved.prefs.save(cx);
        }
        paper::flush(cx);
        async {}
    })
    .detach();
    cx.on_system_notification_response(|response, cx| {
        cx.activate(true);
        show_in(main_window(cx), View::Thread(response.tag.to_string()), cx);
    });
}

/// Run the app until it quits.
pub fn run() {
    let app = Application::with_platform(Rc::new(MacPlatform::new(false)));
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_main(cx);
        }
    });
    app.run(|cx: &mut App| {
        shed_ui_kit::init(cx);
        shortcuts::bind(FEATURES, &Prefs::load().keys, cx);
        menus(cx);
        listen(cx);
        tidy_windows(cx);
        open_main(cx);
        if SEEN {
            cx.activate(true);
        }
    });
}
