use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, Focusable as _, SharedString, Window, actions, div, img, px, uniform_list,
};
use shed_ui_core::fmt::{is_picture, is_prose};
use shed_ui_core::highlight::language;
use shed_ui_core::markdown::{self, Block};
use shed_ui_core::{Entry, FilesCall, Reply};
use shed_ui_kit::{Field, FieldEvent, Icon, Kind, MONO, Theme, button, icon, icon_button, item, segment};

use crate::base::feature::{Feature, Key, Panel};
use crate::base::here::{Here, News, Wish};
use crate::base::keys::Save;
use crate::base::part::{Asks, Part, on, open};
use crate::base::text::{code, copy_button, message};

const ID: &str = "files";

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
}

impl Asks for Files {
    fn here(&self) -> &Entity<Here> {
        &self.here
    }
}

impl Part for Files {
    const PANEL: &'static str = ID;

    fn new(here: Entity<Here>, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            here,
            folders: BTreeMap::new(),
            open: BTreeSet::new(),
            query: None,
            found: None,
            file: None,
        }
    }

    fn panel(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.pane(cx).into_any_element()
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Leaving => {
                self.folders.clear();
                self.open.clear();
                (self.query, self.found, self.file) = (None, None, None);
            }
            News::Shown(ID) | News::Stale(ID) => self.load(window, cx),
            _ => {}
        }
    }

    fn actions(this: &Entity<Self>, root: Div) -> Div {
        let root = on::<_, ToggleFiles>(root, this, |this, _, cx| this.wish(Wish::Panel(ID), cx));
        on::<_, Save>(root, this, |this, window, cx| this.save(window, cx))
    }
}

struct Reading {
    path: String,
    text: String,
    lines: Rc<Vec<String>>,
    prose: Option<Rc<Vec<Block>>>,
    editor: Option<Entity<Field>>,
}

impl Reading {
    fn new(path: String, text: String) -> Self {
        let lines = text.lines().map(|l| l.replace('\t', "    ")).collect();
        let prose = is_prose(&path).then(|| Rc::new(markdown::parse(&text)));
        Self {
            path,
            text,
            lines: Rc::new(lines),
            prose,
            editor: None,
        }
    }

    fn dirty(&self, cx: &gpui::App) -> bool {
        self.editor.as_ref().is_some_and(|e| e.read(cx).text() != self.text)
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

fn lines(path: &str, lines: Rc<Vec<String>>) -> AnyElement {
    let kind = language(path).to_owned();
    let count = lines.len();
    let list = uniform_list("file-lines", count, move |range, _, cx| {
        let t = Theme::of(cx);
        let first = range.start;
        let shown = lines.get(range).unwrap_or_default();
        shown
            .iter()
            .enumerate()
            .map(|(i, line)| {
                div()
                    .flex()
                    .w_full()
                    .h(px(19.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(46.))
                            .pr(px(12.))
                            .text_right()
                            .text_color(t.faint)
                            .child((first + i + 1).to_string()),
                    )
                    .child(div().whitespace_nowrap().child(code(&kind, line, cx)))
            })
            .collect()
    });
    list.flex_1()
        .min_h_0()
        .font_family(MONO)
        .text_size(px(12.))
        .line_height(px(19.))
        .into_any_element()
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

    fn open_file(&mut self, path: String, window: &Window, cx: &mut Context<Self>) {
        let Some(thread) = self.place(cx) else { return };
        if is_picture(&path) {
            self.file = Some(Reading::new(path, String::new()));
            cx.notify();
            return;
        }
        self.ask(
            FilesCall::Read {
                thread,
                path: path.clone(),
            },
            window,
            cx,
            move |this, reply, _, _| {
                if let Reply::Text { text } = reply {
                    this.file = Some(Reading::new(path, text));
                }
            },
        );
    }

    fn edit_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tall = window.viewport_size().height - px(120.);
        let Some(file) = &mut self.file else { return };
        let text = file.text.clone();
        let field = cx.new(|cx| {
            let mut field = Field::new("", cx).many(tall);
            field.indents = true;
            field.set(text, cx);
            field
        });
        cx.subscribe_in(&field, window, |_, field, event, _, cx| match event {
            FieldEvent::Submit => {
                let at = field.read(cx).cursor();
                field.update(cx, |f, cx| {
                    let line = f
                        .text()
                        .get(..at)
                        .and_then(|t| t.rsplit('\n').next())
                        .unwrap_or_default();
                    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                    f.replace(at..at, &format!("\n{indent}"), cx);
                });
            }
            FieldEvent::Changed => cx.notify(),
            _ => {}
        })
        .detach();
        let handle = field.focus_handle(cx);
        file.editor = Some(field);
        window.focus(&handle, cx);
        cx.notify();
    }

    fn save(&self, window: &Window, cx: &Context<Self>) {
        let (Some(thread), Some(file)) = (self.place(cx), &self.file) else {
            return;
        };
        let Some(editor) = file.editor.as_ref().filter(|_| file.dirty(cx)) else {
            return;
        };
        let (path, text) = (file.path.clone(), editor.read(cx).text().to_owned());
        self.ask(
            FilesCall::Save {
                thread,
                path: path.clone(),
                was: file.text.clone(),
                text: text.clone(),
            },
            window,
            cx,
            move |this, _, _, cx| {
                if let Some(file) = this.file.as_mut().filter(|f| f.path == path) {
                    let editor = file.editor.take();
                    *file = Reading::new(path, text);
                    file.editor = editor;
                }
                this.notice("Saved", false, cx);
                this.wish(Wish::Git, cx);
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

    fn file_tools(file: &Reading, cx: &Context<Self>) -> Vec<AnyElement> {
        let (dirty, editing, shown) = (file.dirty(cx), file.editor.is_some(), file.prose.is_some());
        let mut out = Vec::new();
        if is_prose(&file.path) && !editing {
            let preview = segment("prose", "Preview", shown, cx).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(file) = &mut this.file {
                    file.prose = (!shown).then(|| Rc::new(markdown::parse(&file.text)));
                }
                cx.notify();
            }));
            out.push(preview.into_any_element());
        }
        if editing {
            let label = if dirty { "Discard" } else { "Close" };
            let stop = button("discard", label, Kind::Ghost, cx).on_click(cx.listener(|this, _, _, cx| {
                if let Some(file) = &mut this.file {
                    file.editor = None;
                }
                cx.notify();
            }));
            out.push(stop.into_any_element());
        } else if !is_picture(&file.path) {
            let edit = icon_button("edit-file", Icon::Edit, "Edit", cx)
                .on_click(cx.listener(|this, _, window, cx| this.edit_file(window, cx)));
            out.push(edit.into_any_element());
        }
        if dirty {
            let save = button("save", "Save", Kind::Primary, cx)
                .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
            out.push(save.into_any_element());
        }
        out
    }

    fn file_bar(file: &Reading, cx: &Context<Self>) -> gpui::Div {
        let t = Theme::of(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .h(px(38.))
            .child(
                icon_button("up", Icon::Back, "All files", cx).on_click(cx.listener(|this, _, _, cx| {
                    let dirty = this.file.as_ref().is_some_and(|f| f.dirty(cx));
                    if dirty {
                        this.notice("Save or discard your changes first", true, cx);
                    } else {
                        this.file = None;
                    }
                    cx.notify();
                })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(t.muted)
                    .child(file.path.clone()),
            )
            .children(Self::file_tools(file, cx))
            .child(copy_button("copy-path", file.path.clone(), cx))
    }

    fn file_body(&self, file: &Reading, cx: &Context<Self>) -> AnyElement {
        if let Some(editor) = &file.editor {
            return div()
                .flex_1()
                .min_h_0()
                .px(px(14.))
                .py(px(6.))
                .font_family(MONO)
                .text_size(px(12.))
                .line_height(px(19.))
                .child(editor.clone())
                .into_any_element();
        }
        if is_picture(&file.path) {
            let here = self.here.read(cx);
            let cwd = here.open.as_ref().map(|o| o.thread.cwd.clone());
            let folder = cwd.or_else(|| Some(here.project(&here.place()?)?.path.clone()));
            let at = std::path::PathBuf::from(folder.unwrap_or_default()).join(&file.path);
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .p(px(16.))
                .child(img(at).max_w_full().max_h_full())
                .into_any_element();
        }
        match &file.prose {
            Some(blocks) => div()
                .id(SharedString::from(format!("prose-{}", file.path)))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(20.))
                .py(px(12.))
                .child(message("prose", blocks, cx))
                .into_any_element(),
            None => lines(&file.path, Rc::clone(&file.lines)),
        }
    }

    fn pane(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = Theme::of(cx);
        let pane = div().flex().flex_col().size_full();
        if let Some(file) = &self.file {
            return pane.child(Self::file_bar(file, cx)).child(self.file_body(file, cx));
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
