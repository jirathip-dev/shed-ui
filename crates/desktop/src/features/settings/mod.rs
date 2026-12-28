mod overview;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Entity, SharedString, Subscription, Window, actions, div, px};
use shed_ui_core::{Glyph, ThreadCall};
use shed_ui_kit::{Field, Icon, Kind, Theme, button, segment, switch};

use crate::base::feature::{self, Feature, Key, Offer, Page};
use crate::base::here::{Here, News};
use crate::base::look::{card, line};
use crate::base::part::{Asks, Part, Slot, on, open};
use crate::base::stops::OVERVIEW;
use crate::base::{keys, service};

const GENERAL: &str = "app/general";
const SHORTCUTS: &str = "app/shortcuts";

actions!(settings, [OpenSettings]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[Key::new::<OpenSettings>("settings", "Settings", "cmd-,", 17).item("shed-ui", 10, "Settings…")],
    offers: &[Offer::new::<OpenSettings>("Settings", Icon::Gear, 8)],
    pages: &[
        Page::new("General", Glyph::Gear, GENERAL, 1)
            .about("How it looks, copies for new threads, and starting at login")
            .words("appearance light dark system colours changes white space worktree service version"),
        Page::new("Shortcuts", Glyph::Terminal, SHORTCUTS, 5)
            .about("Which keys do what")
            .words("keyboard keys"),
    ],
    ..Feature::new(open::<Settings>)
};

/// The page that leads to all settings, the app's general ones and its shortcuts.
pub struct Settings {
    here: Entity<Here>,
    recording: Option<(&'static str, Subscription)>,
    seek: Entity<Field>,
    _held: Subscription,
}

impl Asks for Settings {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Settings {
    fn new(here: Entity<Here>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let seek = cx.new(|cx| Field::new("Find a setting", cx));
        let held = cx.subscribe_in(&seek, window, |this: &mut Self, _, event, window, cx| {
            this.typed(*event, window, cx);
        });
        Self {
            here,
            recording: None,
            seek,
            _held: held,
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Page(place) if [OVERVIEW, GENERAL, SHORTCUTS].contains(&place.as_str()))
    }

    fn slot(&mut self, slot: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Slot::Page(place) = slot else { return None };
        let body = match place.as_str() {
            SHORTCUTS => self.shortcuts(cx),
            GENERAL => self.general(cx),
            _ => self.overview(window, cx),
        };
        Some(body.into_any_element())
    }

    fn hear(&mut self, news: &News, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(news, News::Leaving) {
            self.recording = None;
            self.seek.update(cx, |field, cx| field.set("", cx));
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, OpenSettings>(root, this, |this, _, cx| this.go(OVERVIEW, cx))
    }
}

impl Settings {
    fn change_lines(&self, cx: &Context<Self>) -> [Div; 2] {
        let hue = |id: &'static str, label: &'static str, blue: bool| {
            segment(id, label, self.here.read(cx).prefs.changes.blue == blue, cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.set_prefs(|p| p.changes.blue = blue, cx);
                    let look = this.here.read(cx).prefs.appearance();
                    Theme::apply(look, window.appearance(), blue, cx);
                },
            ))
        };
        let hues = div()
            .flex()
            .gap(px(2.))
            .child(hue("green", "Green and red", false))
            .child(hue("blue", "Blue and orange", true));
        let calm = self.here.read(cx).prefs.changes.calm;
        let calm_switch = switch("calm", "Hide changes of white space", calm, cx)
            .on_click(cx.listener(move |this, _, _, cx| this.set_prefs(|p| p.changes.calm = !calm, cx)));
        [
            line(
                "Colours of changes",
                "What was added and removed. Blue and orange are easier to tell apart for some eyes.",
                hues,
                cx,
            ),
            line(
                "Hide changes of white space",
                "In the Changes panel and in pull requests.",
                calm_switch,
                cx,
            ),
        ]
    }

    fn general(&self, cx: &Context<Self>) -> Div {
        let look = |id: &'static str, label: &'static str| {
            segment(id, label, self.here.read(cx).prefs.appearance == id, cx).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.set_prefs(|p| id.clone_into(&mut p.appearance), cx);
                    let prefs = &this.here.read(cx).prefs;
                    Theme::apply(prefs.appearance(), window.appearance(), prefs.changes.blue, cx);
                },
            ))
        };
        let looks = div()
            .flex()
            .gap(px(2.))
            .child(look("system", "System"))
            .child(look("light", "Light"))
            .child(look("dark", "Dark"));
        let login = service::starts_at_login();
        let login_switch =
            switch("at-login", "Start at login", login, cx).on_click(cx.listener(move |this, _, _, cx| {
                if let Err(why) = service::start_at_login(!login) {
                    this.notice(why, true, cx);
                }
                cx.notify();
            }));
        let tree = self.here.read(cx).choice.worktree;
        let tree_switch = switch("worktrees", "Its own copy by default", tree, cx).on_click(cx.listener(
            move |this, _, window, cx| {
                let defaults = this.here.update(cx, |here, cx| {
                    here.choice.worktree = !tree;
                    cx.notify();
                    here.choice.clone()
                });
                this.tell(ThreadCall::SetDefaults { defaults }, window, cx);
            },
        ));
        let shed = self
            .here
            .read(cx)
            .snap
            .shed
            .clone()
            .map_or_else(|| "Not running".to_owned(), |v| format!("Version {v}"));
        card(cx)
            .child(line("Appearance", "Follow the system, or always use one.", looks, cx))
            .children(self.change_lines(cx))
            .child(line(
                "Its own copy by default",
                "Give each new thread its own copy of the project, on its own branch.",
                tree_switch,
                cx,
            ))
            .child(line(
                "Start the service at login",
                "Threads keep running with the app closed. This keeps the service there after a restart too.",
                login_switch,
                cx,
            ))
            .child(line("shed", shed, div(), cx))
            .child(line("shed-ui", format!("Version {}", env!("CARGO_PKG_VERSION")), div(), cx).border_b_0())
    }

    fn record(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let this = cx.entity();
        let held = cx.intercept_keystrokes(move |event, _, cx| {
            cx.stop_propagation();
            let key = &event.keystroke;
            let m = key.modifiers;
            let text = key.unparse(gpui::OperatingSystem::Mac);
            let usable = m.platform || m.control || m.alt || key.key.starts_with('f') && key.key.len() > 1;
            let escape = key.key == "escape";
            this.update(cx, |this, cx| {
                if escape || usable {
                    this.recording = None;
                }
                if usable && !escape {
                    this.rebind(id, Some(text), cx);
                }
                cx.notify();
            });
        });
        self.recording = Some((id, held));
        cx.notify();
    }

    fn rebind(&mut self, id: &'static str, to: Option<String>, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let clash = to
            .as_ref()
            .and_then(|to| keys::taken(&feature::keys(here.features), to, &here.prefs.keys, id));
        if let Some(other) = clash {
            self.notice(format!("“{}” already uses those keys", other.name), true, cx);
            return;
        }
        self.set_prefs(
            |p| {
                match to {
                    Some(to) => p.keys.insert(id.to_owned(), to),
                    None => p.keys.remove(id),
                };
            },
            cx,
        );
        let here = self.here.read(cx);
        let (features, own) = (here.features, here.prefs.keys.clone());
        keys::bind(features, &own, cx);
    }

    fn shortcut(&self, key: &'static Key, last: bool, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let recording = self.recording.as_ref().is_some_and(|(id, _)| *id == key.id);
        let changed = self.here.read(cx).prefs.keys.contains_key(key.id);
        let label = if recording {
            "Press keys, or esc".to_owned()
        } else {
            keys::shown(keys::current(key, &self.here.read(cx).prefs.keys))
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(14.))
            .h(px(44.))
            .when(!last, |s| s.border_b_1().border_color(t.border))
            .child(div().flex_1().child(key.name))
            .when(changed, |s| {
                s.child(
                    button(
                        SharedString::from(format!("usual-{}", key.id)),
                        "Reset",
                        Kind::Ghost,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.rebind(key.id, None, cx))),
                )
            })
            .child(
                button(SharedString::from(format!("key-{}", key.id)), label, Kind::Outline, cx)
                    .min_w(px(64.))
                    .when(recording, |s| s.border_color(t.primary))
                    .on_click(cx.listener(move |this, _, _, cx| this.record(key.id, cx))),
            )
    }

    fn shortcuts(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let all = feature::keys(self.here.read(cx).features);
        let rows: Vec<Div> = all
            .iter()
            .enumerate()
            .map(|(i, key)| self.shortcut(key, i + 1 == all.len(), cx))
            .collect();
        div()
            .child(
                div()
                    .pb(px(12.))
                    .text_color(t.muted)
                    .child("Press a shortcut to change it. ⌘1 to ⌘9 open the first nine threads."),
            )
            .child(card(cx).children(rows))
    }
}
