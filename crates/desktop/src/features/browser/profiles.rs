use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, Focusable as _, Subscription, Window, div, px};
use serde::{Deserialize, Serialize};
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, Theme, button, icon_button, item};
use shed_ui_web::Store;

use super::jars::Jars;
use super::{Browser, ID};
use crate::base::here::{Here, Wish};
use crate::base::look::{boxed, cancel, feet, field, titled};
use crate::base::part::{Asks, cover};

const PRIVATE: &str = "private";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Profile {
    id: String,
    name: String,
}

/// What the browser remembers on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    profiles: Vec<Profile>,
    profile: String,
}

impl Kept {
    pub fn store(&self) -> Store {
        match self.profile.as_str() {
            "" => Store::Usual,
            PRIVATE => Store::Private,
            id => Store::Own(id.to_owned()),
        }
    }

    pub fn name(&self) -> &str {
        match self.profile.as_str() {
            "" => "Usual",
            PRIVATE => "Private",
            id => self
                .profiles
                .iter()
                .find(|p| p.id == id)
                .map_or("Usual", |p| p.name.as_str()),
        }
    }

    fn add(&mut self, id: String, name: &str) {
        self.profile.clone_from(&id);
        self.profiles.push(Profile {
            id,
            name: name.to_owned(),
        });
    }

    fn remove(&mut self, id: &str) {
        self.profiles.retain(|p| p.id != id);
        if self.profile == id {
            self.profile.clear();
        }
    }
}

impl Browser {
    pub(super) fn kept(&self, cx: &App) -> Kept {
        self.here.read(cx).prefs.own(ID)
    }

    fn take_profile(&mut self, kept: &Kept, window: &mut Window, cx: &mut Context<Self>) {
        let same = self.kept(cx).profile == kept.profile;
        self.remember(ID, kept, cx);
        if same {
            return;
        }
        if let Some((id, url)) = self.leaf(cx).map(|l| (l.id, l.seen.url.clone())) {
            self.close_leaf(id, window, cx);
            self.new_leaf(window, cx);
            if !url.is_empty() {
                self.browse(&url, window, cx);
            }
        }
    }

    pub(super) fn new_profile(&mut self, store: &Store, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Store::Own(id) = store else { return };
        let mut kept = self.kept(cx);
        kept.add(id.clone(), name);
        self.take_profile(&kept, window, cx);
    }

    fn drop_profile(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let store = Store::Own(id.to_owned());
        let its: Vec<u64> = self.leaves.iter().filter(|l| l.store == store).map(|l| l.id).collect();
        for leaf in its {
            self.close_leaf(leaf, window, cx);
        }
        let mut kept = self.kept(cx);
        kept.remove(id);
        self.remember(ID, &kept, cx);
        store.forget();
    }
}

/// The dialog that chooses whose sign-ins pages use.
pub struct Profiles {
    here: Entity<Here>,
    browser: Entity<Browser>,
    name: Entity<Field>,
    _held: Subscription,
}

impl Asks for Profiles {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Profiles {
    pub(crate) fn cover(browser: &Entity<Browser>, here: &Entity<Here>, window: &Window, cx: &mut App) {
        let name = field("Name, such as Work", "", false, cx);
        let focus = name.focus_handle(cx);
        let view = cx.new(|cx| Self {
            here: here.clone(),
            browser: browser.clone(),
            _held: cx.subscribe_in(&name, window, |this: &mut Self, _, event, window, cx| match event {
                FieldEvent::Submit => this.add(window, cx),
                FieldEvent::Escape => this.wish(Wish::Dismiss, cx),
                _ => {}
            }),
            name,
        });
        cover(here, 420., &view, Some(focus), cx);
    }

    fn take(&self, kept: &Kept, window: &mut Window, cx: &mut Context<Self>) {
        self.browser.update(cx, |b, cx| b.take_profile(kept, window, cx));
        self.wish(Wish::Dismiss, cx);
    }

    fn add(&self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let mut kept = self.browser.read(cx).kept(cx);
        kept.add(Store::fresh(), &name);
        self.take(&kept, window, cx);
    }

    fn rows(kept: &Kept, cx: &Context<Self>) -> Div {
        let fixed = [("", "Usual"), (PRIVATE, "Private")];
        let fixed = fixed.map(|(id, name)| (id.to_owned(), name.to_owned()));
        let own = kept.profiles.iter().map(|p| (p.id.clone(), p.name.clone()));
        let all = fixed.into_iter().chain(own).enumerate().map(|(i, (id, name))| {
            let own = !matches!(id.as_str(), "" | PRIVATE);
            let (chosen, gone) = (id.clone(), id.clone());
            let remove = icon_button(("profile-gone", i), Icon::Trash, "Remove with its sign-ins", cx)
                .size(px(22.))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.browser.update(cx, |b, cx| b.drop_profile(&gone, window, cx));
                    cx.notify();
                }));
            item(("profile", i), Some(Icon::Person), name, kept.profile == id, cx)
                .child(div().flex_1())
                .when(id == PRIVATE, |s| {
                    let note = div().text_color(Theme::of(cx).faint);
                    s.child(note.child("Forgotten when its page closes"))
                })
                .when(own, |s| s.child(remove))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let mut kept = this.browser.read(cx).kept(cx);
                    kept.profile.clone_from(&chosen);
                    this.take(&kept, window, cx);
                }))
        });
        div().flex().flex_col().children(all)
    }
}

impl Render for Profiles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kept = self.browser.read(cx).kept(cx);
        let add = button("profile-ok", "Add", Kind::Primary, cx)
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let copy = button("profile-copy", "From another browser…", Kind::Ghost, cx)
            .on_click(cx.listener(|this, _, window, cx| Jars::cover(&this.browser, &this.here, window, cx)));
        titled("Profiles", &self.here, cx)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .px(px(18.))
                    .child("Each one keeps its own sign-ins. New pages use the chosen one, also those an agent opens.")
                    .child(Self::rows(&kept, cx))
                    .child(boxed(&self.name, cx)),
            )
            .child(
                feet()
                    .child(copy)
                    .child(div().flex_1())
                    .child(cancel(&self.here, cx))
                    .child(add),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_profile_gives_way_to_the_usual_one() {
        let mut kept = Kept::default();
        assert_eq!((kept.store(), kept.name()), (Store::Usual, "Usual"));
        kept.add("a".into(), "Work");
        assert_eq!((kept.store(), kept.name()), (Store::Own("a".into()), "Work"));
        kept.remove("a");
        assert_eq!(kept.store(), Store::Usual);
        kept.profile = PRIVATE.into();
        assert_eq!((kept.store(), kept.name()), (Store::Private, "Private"));
    }
}
