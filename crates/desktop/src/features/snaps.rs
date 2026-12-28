use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, FontWeight, Window, actions, div, px};
use serde::{Deserialize, Serialize};
use shed_ui_core::Glyph;
use shed_ui_kit::{Icon, Kind, Theme, button, item, switch};

use crate::base::feature::{Feature, Key, Offer, Page};
use crate::base::helper::{Helper, follow, once};
use crate::base::here::{Here, News, View, Wish};
use crate::base::keys::{current, shown};
use crate::base::look::{cancel, card, feet, line, titled};
use crate::base::part::{Asks, Part, Slot, cover, on, open};

const ID: &str = "snaps";
const PLACE: &str = "app/pictures";
const HELPER: &str = "snap";

actions!(snaps, [Snap]);

const KEY: Key = Key::new::<Snap>("window-picture", "Picture of a window", "ctrl-alt-cmd-p", 78);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[KEY],
    offers: &[Offer::new::<Snap>("Attach a picture of a window", Icon::Window, 41)],
    pages: &[Page::new("Window pictures", Glyph::Machine, PLACE, 7)
        .about("Show an agent the window of another app")
        .words("screenshot screen recording accessibility sound permission")],
    ..Feature::new(open::<Snaps>)
};

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    everywhere: bool,
    words: bool,
    sound: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Seen {
    id: u32,
    app: String,
    title: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Said {
    kind: String,
    text: String,
    screen: bool,
    words: bool,
    windows: Vec<Seen>,
    files: Vec<PathBuf>,
}

/// Pictures of other apps' windows for the prompt.
pub struct Snaps {
    here: Entity<Here>,
    own: Own,
    watching: Option<(Helper, Vec<String>)>,
    may: Option<(bool, bool)>,
}

impl Asks for Snaps {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Snaps {
    fn new(here: Entity<Here>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let own = here.read(cx).prefs.own(ID);
        let mut this = Self {
            here,
            own,
            watching: None,
            may: None,
        };
        this.watch(window, cx);
        this
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(news, News::Prefs) {
            self.own = self.here.read(cx).prefs.own(ID);
        }
        if matches!(news, News::Prefs | News::Entered | News::Active) {
            self.watch(window, cx);
            if self.here.read(cx).page_place() == Some(PLACE) {
                Self::look(&["may"], window, cx);
            }
        }
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Page(place) if place == PLACE)
    }

    fn slot(&mut self, _: &Slot, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(self.page(cx).into_any_element())
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        on::<_, Snap>(root, this, |_, window, cx| Self::choose(window, cx))
    }
}

fn folder() -> PathBuf {
    std::env::temp_dir().join("shed-ui-windows")
}

fn extras(own: Own) -> Vec<String> {
    let mut words = vec!["--to".to_owned(), folder().display().to_string()];
    words.extend(own.words.then(|| "--words".into()));
    words.extend(own.sound.then(|| "--sound".into()));
    words
}

fn run(words: &[String]) -> Said {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    once(HELPER, &words).unwrap_or_else(|text| Said {
        kind: "failed".into(),
        text,
        ..Said::default()
    })
}

impl Snaps {
    fn watch(&mut self, window: &Window, cx: &mut Context<Self>) {
        let here = self.here.read(cx);
        let mut words = vec!["watch".to_owned(), current(&KEY, &here.prefs.keys).to_owned()];
        words.extend(extras(self.own));
        if !self.own.everywhere || here.alone.is_some() {
            self.watching = None;
            return;
        }
        if self.watching.as_ref().is_some_and(|(_, w)| *w == words) {
            return;
        }
        self.watching = None;
        std::fs::remove_dir_all(folder()).ok();
        let given: Vec<&str> = words.iter().map(String::as_str).collect();
        match Helper::start::<Said>(HELPER, &given) {
            Ok((helper, said)) => {
                self.watching = Some((helper, words));
                follow(said, window, cx, |this, said, window, cx| {
                    if let Some(said) = said {
                        this.heard(said, window, cx);
                    }
                });
            }
            Err(why) => self.notice(why, true, cx),
        }
    }

    fn heard(&self, said: Said, window: &Window, cx: &mut Context<Self>) {
        match said.kind.as_str() {
            "own" => Self::choose(window, cx),
            "taken" => {
                if !self.writes(cx) {
                    self.show(View::Draft(None), cx);
                }
                cx.activate(true);
                window.activate_window();
                self.tell_all(News::Attach(said.files), cx);
            }
            "failed" => self.notice(said.text, true, cx),
            _ => {}
        }
    }

    fn after(
        words: Vec<String>,
        window: &Window,
        cx: &Context<Self>,
        then: impl FnOnce(&mut Self, Said, &Window, &mut Context<Self>) + 'static,
    ) {
        let asked = cx.background_executor().spawn(async move { run(&words) });
        cx.spawn_in(window, async move |this, cx| {
            let said = asked.await;
            this.update_in(cx, |this, window, cx| {
                then(this, said, window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn look(words: &[&str], window: &Window, cx: &Context<Self>) {
        let words = words.iter().map(|&w| w.to_owned()).collect();
        Self::after(words, window, cx, |this, said, _, _| {
            this.may = (said.kind == "may").then_some((said.screen, said.words));
        });
    }

    fn choose(window: &Window, cx: &Context<Self>) {
        Self::after(vec!["windows".into()], window, cx, |this, said, _, cx| {
            if said.kind == "failed" {
                return this.notice(said.text, true, cx);
            }
            let snaps = cx.entity();
            let view = cx.new(|_| Choosing {
                here: this.here.clone(),
                snaps,
                windows: said.windows,
            });
            cover(&this.here, 460., &view, None, cx);
        });
    }

    fn take(own: Own, id: u32, window: &Window, cx: &Context<Self>) {
        let mut words = vec!["take".to_owned(), id.to_string()];
        words.extend(extras(own));
        Self::after(words, window, cx, |this, said, window, cx| this.heard(said, window, cx));
    }

    fn set(&mut self, change: impl FnOnce(&mut Own), window: &Window, cx: &mut Context<Self>) {
        change(&mut self.own);
        self.remember(ID, &self.own, cx);
        self.watch(window, cx);
    }

    fn page(&self, cx: &Context<Self>) -> Div {
        let Own {
            everywhere,
            words,
            sound,
        } = self.own;
        let keys = shown(current(&KEY, &self.here.read(cx).prefs.keys));
        let every = switch("snap-everywhere", "In every app", everywhere, cx).on_click(cx.listener(
            move |this, _, window, cx| {
                this.set(|own| own.everywhere = !everywhere, window, cx);
            },
        ));
        let text = switch("snap-words", "With the window's text", words, cx).on_click(cx.listener(
            move |this, _, window, cx| {
                this.set(|own| own.words = !words, window, cx);
            },
        ));
        let click = switch("snap-sound", "Sound", sound, cx).on_click(cx.listener(move |this, _, window, cx| {
            this.set(|own| own.sound = !sound, window, cx);
        }));
        let allow = |what: &'static str, on: bool| {
            if on {
                return div().child("Allowed").into_any_element();
            }
            button(what, "Allow…", Kind::Outline, cx)
                .on_click(cx.listener(move |_, _, window, cx| Self::look(&["ask", what], window, cx)))
                .into_any_element()
        };
        let (screen, reads) = self.may.unwrap_or_default();
        let about = format!("{keys} takes the window in front, and brings it here. Change the keys under Shortcuts.");
        card(cx)
            .child(line("In every app", about, every, cx))
            .child(line(
                "With the window's text",
                "What its app tells screen readers, as a file beside the picture. Not every app tells much.",
                text,
                cx,
            ))
            .child(line("Sound", "A click for every picture.", click, cx))
            .child(line(
                "Screen recording",
                "macOS wants your permission for pictures of other apps.",
                allow("screen", screen),
                cx,
            ))
            .child(
                line(
                    "Accessibility",
                    "Only for the window's text.",
                    allow("words", reads),
                    cx,
                )
                .border_b_0(),
            )
    }
}

struct Choosing {
    here: Entity<Here>,
    snaps: Entity<Snaps>,
    windows: Vec<Seen>,
}

fn row(seen: &Seen, cx: &App) -> Div {
    let t = Theme::of(cx);
    div()
        .flex()
        .min_w_0()
        .gap(px(8.))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::MEDIUM)
                .child(seen.app.clone()),
        )
        .child(div().min_w_0().truncate().text_color(t.muted).child(seen.title.clone()))
}

impl Render for Choosing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.windows.iter().map(|seen| {
            let id = seen.id;
            item(("snap", id), Some(Icon::Window), "", false, cx)
                .child(row(seen, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.here.update(cx, |_, cx| cx.emit(Wish::Dismiss));
                    this.snaps
                        .update(cx, |snaps, cx| Snaps::take(snaps.own, id, window, cx));
                }))
        });
        let list = div()
            .id("snap-windows")
            .flex()
            .flex_col()
            .max_h(px(420.))
            .overflow_y_scroll()
            .px(px(10.))
            .children(rows)
            .when(self.windows.is_empty(), |s| s.child("No other app has a window open"));
        titled("Picture of a window", &self.here, cx)
            .child(list)
            .child(feet().child(cancel(&self.here, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_program_prints_is_understood() {
        let said = |line: &str| serde_json::from_str::<Said>(line).unwrap();
        let windows = said(r#"{"kind":"windows","windows":[{"id":7,"pid":1,"app":"Notes","title":"List"}]}"#);
        assert_eq!((windows.windows[0].id, windows.windows[0].title.as_str()), (7, "List"));
        assert!(said(r#"{"kind":"may","screen":true,"words":false}"#).screen);
        assert_eq!(said(r#"{"kind":"taken","files":["/a/b.png"]}"#).files.len(), 1);
    }

    #[test]
    fn the_text_and_the_sound_are_asked_for_only_when_they_are_on() {
        let words = |own| extras(own).split_off(2);
        assert_eq!(words(Own::default()).len(), 0);
        let own = Own {
            words: true,
            sound: true,
            ..Own::default()
        };
        assert_eq!(words(own), ["--words", "--sound"]);
    }
}
