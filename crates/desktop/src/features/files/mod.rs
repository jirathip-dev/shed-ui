mod pack;
mod peek;
mod reading;
mod seek;
mod table;
mod writing;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Entity, Subscription, Task, Window, actions, div, px};
use serde::{Deserialize, Serialize};
use shed_ui_core::face::is_text;
use shed_ui_core::{Entry, FilesCall, Reply};
use shed_ui_kit::{Field, FieldEvent, Icon, Theme, icon, item, segment};

use crate::base::feature::{Feature, Key, Panel};
use crate::base::here::{Here, News, Wish};
use crate::base::keys::Save;
use crate::base::look::{card, line};
use crate::base::noting::{Noted, Noting};
use crate::base::part::{Asks, Part, Slot, on, open};
use crate::base::seeking::Seeking;
use crate::base::uploads::kept;
use peek::Peek;
use reading::Reading;
use writing::{Spot, Unsaved};

const ID: &str = "files";
const PLACE: &str = "app/chat";

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct Own {
    over: bool,
}

actions!(files, [ToggleFiles]);

pub(crate) const FEATURE: Feature = Feature {
    keys: &[
        Key::new::<ToggleFiles>("files", "Files", "cmd-shift-e", 10)
            .item("View", 22, "Files")
            .everywhere::<ToggleFiles>(),
        Key::new::<Save>("save", "Save the open file, or stash the prompt", "cmd-s", 12),
    ],
    panel: Some(Panel {
        id: ID,
        name: "Files",
        tip: "Files (⌘⇧E)",
        icon: Icon::Folder,
        rank: 2,
        needs_thread: false,
        needs_git: false,
        tab: true,
    }),
    ..Feature::new(open::<Files>)
};

/// The files panel: a tree, or one file.
pub struct Files {
    here: Entity<Here>,
    folders: BTreeMap<String, Vec<Entry>>,
    open: BTreeSet<String>,
    query: Option<Entity<Field>>,
    found: Option<Vec<String>>,
    file: Option<Reading>,
    picked: Option<(usize, usize)>,
    note: Entity<Noting>,
    seeking: Option<(Entity<Seeking>, Subscription)>,
    kept: BTreeMap<Spot, Unsaved>,
    later: Option<Task<()>>,
    _held: Subscription,
}

impl Asks for Files {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Files {
    const PANEL: &'static str = ID;

    fn new(here: Entity<Here>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let note = cx.new(|cx| Noting::new(&here, window, cx));
        Self {
            here,
            folders: BTreeMap::new(),
            open: BTreeSet::new(),
            query: None,
            found: None,
            file: None,
            picked: None,
            _held: cx.subscribe(&note, |this, _, _: &Noted, cx| {
                this.picked = None;
                cx.notify();
            }),
            note,
            seeking: None,
            kept: BTreeMap::new(),
            later: None,
        }
    }

    fn panel(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.pane(cx).into_any_element()
    }

    fn fills(slot: &Slot) -> bool {
        matches!(slot, Slot::Panel(ID)) || matches!(slot, Slot::Page(place) if place == PLACE)
    }

    fn slot(&mut self, slot: &Slot, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match slot {
            Slot::Page(_) => self.settings(cx).into_any_element(),
            _ => self.panel(window, cx),
        })
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => {
                self.save(window, cx);
                self.folders.clear();
                self.open.clear();
                (self.query, self.found) = (None, None);
                self.close_file(cx);
            }
            News::Shown(ID) | News::Stale(ID) => self.load(window, cx),
            News::Beside if self.here.read(cx).tab == Some(ID) => self.seek_word(window, cx),
            News::Look(upload) => match kept(upload) {
                Some(path) => Peek::large(&self.here.clone(), path, None, window, cx),
                None => self.notice("This file is no longer on this computer", true, cx),
            },
            News::File(path, line) => self.go_to(path, *line, window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, ToggleFiles>(root, this, |this, _, cx| this.wish(Wish::Panel(ID), cx));
        on::<_, Save>(root, this, |this, window, cx| this.save(window, cx))
    }
}

fn tree(folders: &BTreeMap<String, Vec<Entry>>, open: &BTreeSet<String>, at: &str, depth: u8) -> Vec<(u8, Entry)> {
    let mut out = Vec::new();
    for entry in folders.get(at).into_iter().flatten() {
        out.push((depth, entry.clone()));
        if entry.folder && open.contains(&entry.path) {
            out.extend(tree(folders, open, &entry.path, depth.saturating_add(1)));
        }
    }
    out
}

impl Files {
    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.query.is_none() {
            let field = cx.new(|cx| Field::new("Find a file", cx));
            cx.subscribe_in(&field, window, |this, field, event, window, cx| match event {
                FieldEvent::Changed => {
                    let query = field.read(cx).text().to_owned();
                    this.find_files(query, window, cx);
                }
                FieldEvent::Escape => field.update(cx, |f, cx| f.set("", cx)),
                _ => {}
            })
            .detach();
            self.query = Some(field);
        }
        let open: Vec<String> = self.open.iter().cloned().collect();
        self.read_folder(String::new(), window, cx);
        for path in open {
            self.read_folder(path, window, cx);
        }
    }

    fn read_folder(&self, path: String, window: &Window, cx: &Context<Self>) {
        let Some(thread) = self.place(cx) else { return };
        let asked = thread.clone();
        self.ask_or(
            FilesCall::List {
                thread,
                path: path.clone(),
            },
            window,
            cx,
            {
                let path = path.clone();
                move |this, reply, _, cx| {
                    if let Reply::Entries { entries } = reply
                        && this.place(cx) == Some(asked)
                    {
                        this.folders.insert(path, entries);
                    }
                }
            },
            move |this, _, _, _| {
                this.folders.remove(&path);
                this.open.remove(&path);
            },
        );
    }

    fn find_files(&mut self, query: String, window: &Window, cx: &mut Context<Self>) {
        if query.trim().is_empty() {
            self.found = None;
            cx.notify();
            return;
        }
        let Some(thread) = self.place(cx) else { return };
        self.ask(
            FilesCall::Find {
                thread,
                query: query.clone(),
            },
            window,
            cx,
            move |this, reply, _, cx| {
                let now = this.query.as_ref().map(|q| q.read(cx).text().to_owned());
                if let Reply::Names { names } = reply
                    && now.as_ref() == Some(&query)
                {
                    this.found = Some(names);
                }
            },
        );
    }

    fn turn_folder(&mut self, path: String, window: &Window, cx: &mut Context<Self>) {
        if !self.open.remove(&path) {
            self.open.insert(path.clone());
            self.read_folder(path, window, cx);
        }
        cx.notify();
    }

    fn open_file(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_at(path, None, window, cx);
    }

    fn go_to(&mut self, path: &str, line: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        if self.here.read(cx).place().is_none() {
            return;
        }
        let folder = self.folder(cx).unwrap_or_default();
        let given = Path::new(path);
        if given.is_absolute() && !given.starts_with(&folder) && given.is_file() {
            return Peek::large(&self.here.clone(), given.to_owned(), line, window, cx);
        }
        let near = folder.join(given);
        if self.own(cx).over && near.is_file() {
            return Peek::large(&self.here.clone(), near, line, window, cx);
        }
        let path = given.strip_prefix(&folder).unwrap_or(given).display().to_string();
        if self.here.read(cx).tab != Some(ID) {
            self.wish(Wish::Panel(ID), cx);
        }
        self.open_at(path, line, window, cx);
    }

    fn own(&self, cx: &App) -> Own {
        self.here.read(cx).prefs.own(ID)
    }

    fn settings(&self, cx: &Context<Self>) -> Div {
        let own = self.own(cx);
        let choice = |id: &'static str, label: &'static str, over: bool| {
            segment(id, label, own.over == over, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.remember(ID, &Own { over }, cx)))
        };
        let choices = div().flex().gap(px(2.));
        let choices = choices
            .child(choice("links-beside", "Beside the thread", false))
            .child(choice("links-over", "Over it", true));
        let about = "Where a file in a message opens. A file outside the project always opens over the thread.";
        card(cx)
            .mt(px(14.))
            .child(line("File links", about, choices, cx).border_b_0())
    }

    fn folder(&self, cx: &App) -> Option<PathBuf> {
        self.here.read(cx).folder()
    }

    fn open_at(&mut self, path: String, line: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.place(cx) else { return };
        self.save(window, cx);
        if !is_text(&path) {
            self.read_on(Reading::new(thread, path, String::new(), None), cx);
            self.preview(window, cx);
            return;
        }
        let (wanted, place) = (path.clone(), thread.clone());
        self.ask_or(
            FilesCall::Read {
                thread: thread.clone(),
                path: path.clone(),
            },
            window,
            cx,
            move |this, reply, window, cx| {
                if let Reply::Text { text } = reply {
                    this.read_on(Reading::new(thread, path, text, line), cx);
                    this.take_up(window, cx);
                    if line.is_none() {
                        this.preview(window, cx);
                    }
                }
            },
            move |this, why, window, cx| this.seek(place, wanted, line, why, window, cx),
        );
    }

    fn seek(&self, thread: String, path: String, line: Option<u32>, why: String, window: &Window, cx: &Context<Self>) {
        let query = path.clone();
        self.ask(
            FilesCall::Find { thread, query },
            window,
            cx,
            move |this, reply, window, cx| {
                let Reply::Names { names } = reply else { return };
                let end = format!("/{path}");
                let mut fits = names.into_iter().filter(|n| n.ends_with(&end));
                match (fits.next(), fits.next()) {
                    (Some(only), None) => this.open_at(only, line, window, cx),
                    _ => this.notice(why, true, cx),
                }
            },
        );
    }

    fn entry(&self, depth: u8, e: &Entry, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let (path, folder) = (e.path.clone(), e.folder);
        let open = self.open.contains(&path);
        let glyph = match (folder, open) {
            (true, true) => Icon::Down,
            (true, false) => Icon::Right,
            _ => Icon::File,
        };
        item(format!("entry-{path}"), None, "", false, cx)
            .pl(px(14.0f32.mul_add(f32::from(depth), 8.)))
            .child(icon(glyph, if folder { 12. } else { 13. }, t.faint))
            .child(div().flex_1().min_w_0().truncate().child(e.name.clone()))
            .on_click(cx.listener(move |this, _, window, cx| {
                if folder {
                    this.turn_folder(path.clone(), window, cx);
                } else {
                    this.open_file(path.clone(), window, cx);
                }
            }))
            .into_any_element()
    }

    fn entries(&self, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let rows: Vec<AnyElement> = match &self.found {
            Some(found) => found
                .iter()
                .map(|path| {
                    let to = path.clone();
                    item(format!("found-{path}"), Some(Icon::File), path.clone(), false, cx)
                        .on_click(cx.listener(move |this, _, window, cx| this.open_file(to.clone(), window, cx)))
                        .into_any_element()
                })
                .collect(),
            None => tree(&self.folders, &self.open, "", 0)
                .iter()
                .map(|(depth, e)| self.entry(*depth, e, cx))
                .collect(),
        };
        let none = rows.is_empty();
        div()
            .id("entries")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(6.))
            .pb(px(8.))
            .children(rows)
            .when(none, |s| {
                s.child(div().p(px(12.)).text_color(t.faint).child("Nothing here"))
            })
            .into_any_element()
    }

    fn pane(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let pane = div().flex().flex_col().size_full();
        if let Some(file) = &self.file {
            let seeking = self.seeking.as_ref().map(|(seeking, _)| seeking.clone());
            return pane
                .child(Self::file_bar(file, cx))
                .children(seeking)
                .children(Self::clash(file, cx))
                .child(self.file_body(file, cx))
                .child(self.note.clone());
        }
        let find = self.query.clone().map(|query| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(7.))
                .h(px(30.))
                .mx(px(10.))
                .my(px(8.))
                .px(px(8.))
                .rounded(px(8.))
                .bg(t.hover)
                .child(icon(Icon::Search, 14., t.faint))
                .child(div().flex_1().min_w_0().child(query))
        });
        pane.children(find).child(self.entries(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_shows_what_is_inside_open_folders() {
        let entry = |path: &str, folder| Entry {
            name: path.rsplit('/').next().unwrap().into(),
            path: path.into(),
            folder,
        };
        let folders = BTreeMap::from([
            (String::new(), vec![entry("src", true), entry("a.md", false)]),
            ("src".into(), vec![entry("src/lib.rs", false)]),
        ]);
        let names = |open: &BTreeSet<String>| {
            tree(&folders, open, "", 0)
                .into_iter()
                .map(|(d, e)| (d, e.name))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&BTreeSet::new()).len(), 2);
        let open = BTreeSet::from(["src".to_owned()]);
        assert_eq!(names(&open).get(1), Some(&(1, "lib.rs".into())));
    }
}
