use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, FontWeight, Window, div, px};
use serde::Deserialize;
use shed_ui_kit::{Icon, Kind, Theme, button, item};
use shed_ui_web::{Cookie, Store};
use tokio::sync::oneshot;

use super::Browser;
use crate::base::helper::once;
use crate::base::here::{Here, Wish};
use crate::base::look::{cancel, feet, titled};
use crate::base::part::{Asks, cover};

const HELPER: &str = "jar";
const FULL_ACCESS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Place {
    folder: String,
    name: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Found {
    id: String,
    name: String,
    open: bool,
    profiles: Vec<Place>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Kept {
    name: String,
    value: String,
    host: String,
    path: String,
    secure: bool,
    hidden: bool,
    ends: Option<f64>,
    site: Option<String>,
}

impl From<Kept> for Cookie {
    fn from(k: Kept) -> Self {
        Self {
            name: k.name,
            value: k.value,
            host: k.host,
            path: k.path,
            secure: k.secure,
            hidden: k.hidden,
            ends: k.ends,
            site: k.site,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Said {
    kind: String,
    text: String,
    access: bool,
    browsers: Vec<Found>,
    cookies: Vec<Kept>,
    skipped: usize,
}

fn ask(words: &[&str]) -> Result<Said, (String, bool)> {
    let said: Said = once(HELPER, words).map_err(|e| (e, false))?;
    if said.kind == "failed" {
        Err((said.text, said.access))
    } else {
        Ok(said)
    }
}

fn called(browser: &Found, place: &Place) -> String {
    if browser.profiles.len() == 1 || place.name == browser.name {
        browser.name.clone()
    } else {
        format!("{}, {}", browser.name, place.name)
    }
}

fn result(name: &str, count: usize, skipped: usize) -> String {
    let left = if skipped == 0 {
        String::new()
    } else {
        format!(". {skipped} could not be used here")
    };
    let word = if count == 1 { "cookie" } else { "cookies" };
    format!("{name}: {count} {word} copied{left}")
}

/// The dialog that copies the sign-ins of another browser into a new profile.
pub struct Jars {
    here: Entity<Here>,
    browser: Entity<Browser>,
    found: Option<Vec<Found>>,
    busy: Option<String>,
    trouble: Option<(String, bool)>,
}

impl Asks for Jars {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Jars {
    pub(super) fn cover(browser: &Entity<Browser>, here: &Entity<Here>, window: &Window, cx: &mut App) {
        let view = cx.new(|cx| {
            Self::look(window, cx);
            Self {
                here: here.clone(),
                browser: browser.clone(),
                found: None,
                busy: None,
                trouble: None,
            }
        });
        cover(here, 420., &view, None, cx);
    }

    fn look(window: &Window, cx: &Context<Self>) {
        let asked = cx.background_executor().spawn(async { ask(&["list"]) });
        cx.spawn_in(window, async move |this, cx| {
            let said = asked.await;
            this.update(cx, |this, cx| {
                (this.found, this.trouble) = match said {
                    Ok(said) => (Some(said.browsers), None),
                    Err(why) => (Some(Vec::new()), Some(why)),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn take(&mut self, (id, folder, name): (String, String, String), window: &Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        (self.busy, self.trouble) = (Some(name.clone()), None);
        let asked = cx
            .background_executor()
            .spawn(async move { ask(&["take", &id, &folder]) });
        cx.spawn_in(window, async move |this, cx| {
            let said = match asked.await {
                Ok(said) if said.cookies.is_empty() => Err(("There is nothing to copy".to_owned(), false)),
                other => other,
            };
            let said = match said {
                Ok(said) => said,
                Err(why) => {
                    let sorry = |this: &mut Self, cx: &mut Context<Self>| {
                        (this.busy, this.trouble) = (None, Some(why));
                        cx.notify();
                    };
                    return this.update(cx, sorry).unwrap_or_default();
                }
            };
            let cookies: Vec<Cookie> = said.cookies.into_iter().map(Into::into).collect();
            let skipped = said.skipped + cookies.len();
            let store = Store::Own(Store::fresh());
            let (send, filled) = oneshot::channel();
            store.fill(&cookies, |count| {
                send.send(count).ok();
            });
            let count = filled.await.unwrap_or_default();
            let done = this.update_in(cx, |this, window, cx| {
                this.browser
                    .update(cx, |b, cx| b.new_profile(&store, &name, window, cx));
                this.notice(result(&name, count, skipped.saturating_sub(count)), false, cx);
                this.wish(Wish::Dismiss, cx);
            });
            if done.is_err() {
                store.forget();
            }
        })
        .detach();
        cx.notify();
    }

    fn rows(&self, cx: &Context<Self>) -> Div {
        let t = Theme::of(cx);
        let rows = self.found.iter().flatten().flat_map(|browser| {
            let places = browser.profiles.iter().map(move |place| (browser, place));
            places.map(|(browser, place)| {
                let name = called(browser, place);
                let id = gpui::SharedString::from(format!("{}/{}", browser.id, place.folder));
                let pick = (browser.id.clone(), place.folder.clone(), name.clone());
                let off = browser.open || self.busy.is_some();
                let note = match &self.busy {
                    Some(busy) if *busy == name => "Copying…",
                    _ if browser.open => "Close it first",
                    _ => "",
                };
                item(id, Some(Icon::Person), name, false, cx)
                    .child(div().text_color(t.faint).child(note))
                    .when(off, |s| s.opacity(0.6))
                    .when(!off, |s| {
                        s.on_click(cx.listener(move |this, _, window, cx| this.take(pick.clone(), window, cx)))
                    })
            })
        });
        div().flex().flex_col().children(rows)
    }
}

impl Render for Jars {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(cx);
        let note = match &self.found {
            None => Some("Looking for browsers…"),
            Some(all) if all.is_empty() && self.trouble.is_none() => Some("No other browser with sign-ins was found."),
            Some(_) => None,
        };
        let again = button("jars-again", "Look again", Kind::Outline, cx)
            .on_click(cx.listener(|_, _, window, cx| Self::look(window, cx)));
        let trouble = self.trouble.clone().map(|(why, access)| {
            let open = button("jars-access", "Open System Settings", Kind::Outline, cx)
                .on_click(|_, _, cx| cx.open_url(FULL_ACCESS));
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(8.))
                .child(div().text_color(t.bad).font_weight(FontWeight::MEDIUM).child(why))
                .when(access, |s| s.child(open))
        });
        titled("Sign-ins from another browser", &self.here, cx)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .px(px(18.))
                    .child(
                        "This copies its cookies once into a new profile here. macOS may ask for the key they are \
                         locked with. Agents that use this browser are then signed in too.",
                    )
                    .children(note.map(|n| div().text_color(t.faint).child(n)))
                    .child(self.rows(cx))
                    .children(trouble),
            )
            .child(feet().child(cancel(&self.here, cx)).child(again))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copied_profile_says_where_it_is_from() {
        let place = |name: &str| Place {
            folder: name.into(),
            name: name.into(),
        };
        let mut chrome = Found {
            name: "Chrome".into(),
            profiles: vec![place("Work")],
            ..Found::default()
        };
        assert_eq!(called(&chrome, &chrome.profiles[0]), "Chrome");
        chrome.profiles.push(place("Home"));
        assert_eq!(called(&chrome, &chrome.profiles[1]), "Chrome, Home");
        assert_eq!(result("Chrome", 1, 0), "Chrome: 1 cookie copied");
        assert_eq!(
            result("Chrome", 12, 3),
            "Chrome: 12 cookies copied. 3 could not be used here"
        );
    }
}
