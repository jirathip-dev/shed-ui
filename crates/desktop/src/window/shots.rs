use std::time::Duration;

use gpui::{
    Context, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, ScrollDelta, ScrollEvent, Window, point, px, size,
};
use shed_ui_kit::{Appearance, Theme};

use super::workspace::Workspace;
use crate::base::apart::Apart;
use crate::base::here::{News, View};
use crate::base::part::Asks;

const TOUR: &str = "size 1280 820
wait 2500
look dark
home
save {}/home-dark.png
look light
save {}/home-light.png
thread New sign-in page
wait 800
save {}/rows-light.png
look dark
save {}/rows-dark.png
sidebar 360
save {}/rows-wide-dark.png
sidebar 264
thread Dark mode for charts
wait 800
key cmd-i
save {}/details-dark.png
look light
save {}/details-light.png
key cmd-i
thread Album page
wait 800
type Use the same loading order as
press 120 268
pull 150 300
pull 700 700
save {}/drag-light.png
look dark
save {}/drag-dark.png
let 700 700
save {}/dropped-dark.png
key cmd-shift-e
wait 800
save {}/panel-dark.png
look light
save {}/panel-light.png
menu thread-more
save {}/thread-menu-light.png
key escape
key cmd-shift-e
key cmd-k
save {}/search-light.png
type sign
wait 600
save {}/search-found-light.png
look dark
save {}/search-found-dark.png
type  in with a code
wait 600
save {}/search-start-dark.png
key enter
wait 800
save {}/new-dark.png
menu agent
save {}/new-agent-dark.png
key escape
menu project
save {}/new-project-dark.png
key escape
look light
save {}/new-light.png
size 760 620
save {}/new-narrow-light.png
size 1280 820
thread Album page
wait 800
save {}/thread-light.png
menu agent
save {}/thread-agent-light.png
quit";

fn whole(script: &str) -> String {
    let lines = script.lines().map(|line| match line.trim().strip_prefix("tour ") {
        Some(folder) => {
            std::fs::create_dir_all(folder).ok();
            TOUR.replace("{}", folder)
        }
        None => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn number(word: Option<&str>) -> f32 {
    word.and_then(|w| w.parse().ok()).unwrap_or_default()
}

fn mouse(verb: &str, mut words: std::str::SplitWhitespace<'_>, window: &mut Window, cx: &mut gpui::App) {
    let position = point(px(number(words.next())), px(number(words.next())));
    let button = MouseButton::Left;
    let click_count = words.next().and_then(|w| w.parse().ok()).unwrap_or(1);
    let modifiers = Modifiers {
        shift: verb == "shift",
        ..Modifiers::default()
    };
    let down = PlatformInput::MouseDown(MouseDownEvent {
        button,
        modifiers,
        position,
        click_count,
        ..MouseDownEvent::default()
    });
    let up = PlatformInput::MouseUp(MouseUpEvent {
        button,
        modifiers,
        position,
        click_count,
    });
    let events = match verb {
        "click" | "shift" => vec![down, up],
        "press" => vec![down],
        "let" => vec![up],
        _ => vec![PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: (verb == "pull").then_some(button),
            ..MouseMoveEvent::default()
        })],
    };
    for event in events {
        window.dispatch_event(event, cx);
    }
}

fn write(text: &str, window: &mut Window, cx: &mut gpui::App) {
    for c in text.chars() {
        let key = if c == ' ' {
            "space".to_owned()
        } else {
            c.to_lowercase().to_string()
        };
        let stroke = Keystroke {
            modifiers: Modifiers::default(),
            key,
            key_char: Some(c.to_string()),
        };
        window.dispatch_keystroke(stroke, cx);
    }
}

fn place(this: &Workspace, verb: &str, rest: &str, cx: &mut Context<Workspace>) {
    let named = |this: &Workspace, cx: &Context<Workspace>| {
        let threads = &this.here.read(cx).snap.threads;
        threads.iter().find(|t| t.title == rest).map(|t| t.id.clone())
    };
    match verb {
        "go" => this.go(rest, cx),
        "home" => this.show(View::Home, cx),
        "menu" => this.toggle_menu(rest, cx),
        "sidebar" => this.here.update(cx, |here, cx| {
            here.prefs.sidebar = number(Some(rest));
            cx.notify();
        }),
        _ => {
            if let Some(id) = named(this, cx) {
                this.show(View::Thread(id), cx);
            }
        }
    }
}

fn play_alone(step: &'static str, cx: &mut gpui::App) {
    let own = cx
        .try_global::<Apart>()
        .and_then(|apart| apart.alone.values().next().copied());
    if let Some(own) = own {
        own.update(cx, |_, window, cx| {
            window.draw(cx).clear(cx);
            play(step, window, cx);
        })
        .ok();
    }
}

fn play(step: &'static str, window: &mut Window, cx: &mut gpui::App) {
    let (verb, rest) = step.split_once(' ').unwrap_or((step, ""));
    let mut words = rest.split_whitespace();
    match verb {
        "key" => {
            if let Ok(key) = Keystroke::parse(rest) {
                window.dispatch_keystroke(key, cx);
            }
        }
        "free" => {
            if let Ok(keystroke) = Keystroke::parse(rest) {
                window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            }
        }
        "type" => write(rest, window, cx),
        "click" | "shift" | "move" | "press" | "pull" | "let" => mouse(verb, words, window, cx),
        "scroll" => {
            let position = point(px(number(words.next())), px(number(words.next())));
            let delta = ScrollDelta::Pixels(point(px(0.), px(number(words.next()))));
            let event = ScrollEvent {
                position,
                delta,
                ..ScrollEvent::default()
            };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        }
        "go" | "home" | "menu" | "thread" | "sidebar" => {
            if let Some(this) = window.root::<Workspace>().flatten() {
                this.update(cx, |this, cx| place(this, verb, rest, cx));
            }
        }
        "own" => play_alone(rest, cx),
        "attach" => {
            if let Some(this) = window.root::<Workspace>().flatten() {
                this.update(cx, |this, cx| this.spread(&News::Attach(vec![rest.into()]), window, cx));
            }
        }
        "draw" => {
            window.refresh();
            window.draw(cx).clear(cx);
        }
        "size" => window.resize(size(px(number(words.next())), px(number(words.next())))),
        "look" => {
            let look = if rest == "light" {
                Appearance::Light
            } else {
                Appearance::Dark
            };
            Theme::apply(look, window.appearance(), false, cx);
        }
        "save" => match window.render_to_image().map(|image| image.save(rest)) {
            Ok(Ok(())) => {}
            other => drop(std::fs::write(format!("{rest}.txt"), format!("{other:?}"))),
        },
        "quit" => cx.quit(),
        _ => {}
    }
}

pub fn run(window: &Window, cx: &Context<Workspace>) {
    let Some(file) = std::env::var_os("SHED_UI_SHOTS") else {
        return;
    };
    let script = whole(&std::fs::read_to_string(file).unwrap_or_default());
    window
        .spawn(cx, async move |cx| {
            let steps = script.leak().lines().map(str::trim).filter(|s| !s.is_empty());
            let steps = steps.flat_map(|s| {
                let drawn: &[&'static str] = if [
                    "save ", "click ", "shift ", "move ", "scroll ", "press ", "pull ", "let ",
                ]
                .iter()
                .any(|v| s.starts_with(v))
                {
                    &["draw", "wait 250", "draw", "wait 50"]
                } else {
                    &[]
                };
                drawn.iter().copied().chain([s])
            });
            for step in steps {
                let pause = step.strip_prefix("wait ").and_then(|ms| ms.parse().ok()).unwrap_or(120);
                if !step.starts_with("wait ") {
                    cx.update(|window, cx| play(step, window, cx)).ok();
                }
                cx.background_executor().timer(Duration::from_millis(pause)).await;
            }
        })
        .detach();
}
