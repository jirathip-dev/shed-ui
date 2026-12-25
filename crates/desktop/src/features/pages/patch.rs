use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, px};
use shed_ui_core::diff::{self, File, Kind, Line};
use shed_ui_core::{Block, Page, Patch, Remark, Tone, markdown};
use shed_ui_kit::{Icon, Theme, icon, tag};

use super::ask::Ask;
use super::{Pages, Spot};
use crate::base::diffs::{code_line, file_line};
use crate::base::look::color;
use crate::base::text::message;

type Said = Rc<Vec<markdown::Block>>;

#[derive(Default)]
pub(super) struct Patches {
    files: BTreeMap<usize, Rc<Vec<File>>>,
    said: BTreeMap<(usize, usize), Said>,
    turned: BTreeSet<String>,
    pub(super) calm: bool,
}

fn patches(page: &Page) -> impl Iterator<Item = &Patch> {
    page.blocks.iter().filter_map(|b| match b {
        Block::Diff(patch) => Some(patch),
        _ => None,
    })
}

fn quiet(files: Vec<File>, patch: &Patch) -> Vec<File> {
    let marked = |f: &File| patch.marks.iter().any(|m| m.path == f.path);
    let one = |f: File| if marked(&f) { vec![f] } else { diff::calm(vec![f]) };
    files.into_iter().flat_map(one).collect()
}

impl Patches {
    pub(super) fn clear(&mut self) {
        *self = Self {
            calm: self.calm,
            ..Self::default()
        };
    }

    fn is_open(&self, patch: &Patch, name: &str) -> bool {
        patch.seen.iter().any(|p| p == name) == self.turned.contains(name)
    }

    pub(super) fn turn(&mut self, before: Option<&Page>, now: &Page) {
        let seen = |page| -> BTreeSet<&String> { patches(page).flat_map(|p| &p.seen).collect() };
        let before = before.map_or_default(seen);
        for path in before.symmetric_difference(&seen(now)) {
            self.turned.remove(*path);
        }
    }

    pub(super) fn spots(&mut self, block: usize, patch: &Patch) -> Vec<Spot> {
        let mut spots = Vec::new();
        let mut files = diff::parse(&patch.text);
        if self.calm {
            files = quiet(files, patch);
        }
        for (f, file) in files.iter().enumerate() {
            spots.push(Spot::File(block, f));
            if !self.is_open(patch, &file.path) {
                continue;
            }
            for (l, line) in file.lines.iter().enumerate() {
                spots.push(Spot::Line(block, f, l));
                let marks = patch.marks.iter().enumerate();
                let here = marks.filter(|(_, mark)| mark.is_on(&file.path, line));
                spots.extend(here.map(|(m, _)| Spot::Mark(block, m)));
            }
        }
        self.files.insert(block, Rc::new(files));
        for (m, mark) in patch.marks.iter().enumerate() {
            self.said.insert((block, m), Rc::new(markdown::parse(&mark.text)));
        }
        spots
    }
}

impl Pages {
    pub(super) fn patch_file(&self, block: usize, file: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let t = Theme::of(cx);
        let page = self.page.clone()?;
        let Block::Diff(patch) = page.blocks.get(block)? else {
            return None;
        };
        let files = Rc::clone(self.patches.files.get(&block)?);
        let file = files.get(file)?;
        let (name, open) = (file.path.clone(), self.patches.is_open(patch, &file.path));
        let stale = patch.stale.contains(&name);
        let row = file_line(file, open, cx)
            .when(stale, |s| s.child(tag("Changed since you viewed it", t.warn)))
            .children(self.viewed(patch, &name, cx));
        let row = row.on_click(cx.listener(move |this, _, _, cx| {
            if !this.patches.turned.remove(&name) {
                this.patches.turned.insert(name.clone());
            }
            this.respot();
            cx.notify();
        }));
        Some(row.into_any_element())
    }

    fn viewed(&self, patch: &Patch, name: &str, cx: &Context<Self>) -> Option<AnyElement> {
        let t = Theme::of(cx);
        let action = patch.file.clone()?.on_file(name);
        let on = patch.seen.iter().any(|p| p == name);
        let tick = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(13.))
            .rounded(px(3.5))
            .border_1()
            .border_color(if on { t.primary } else { t.faint })
            .when(on, |s| s.bg(t.primary).child(icon(Icon::Check, 10., t.on_primary)));
        let button = div()
            .id(SharedString::from(format!("viewed-{name}")))
            .role(gpui::accesskit::Role::CheckBox)
            .aria_label(action.name.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .pl(px(6.))
            .text_color(t.muted)
            .hover(move |s| s.text_color(t.fg))
            .when(self.busy, |s| s.opacity(0.5))
            .child(tick)
            .child(action.name.clone())
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.act(action.clone(), window, cx);
            }));
        Some(button.into_any_element())
    }

    pub(super) fn patch_line(&self, at: (usize, usize, usize), cx: &Context<Self>) -> Option<AnyElement> {
        let page = self.page.clone()?;
        let Block::Diff(patch) = page.blocks.get(at.0)? else {
            return None;
        };
        let files = Rc::clone(self.patches.files.get(&at.0)?);
        let file = files.get(at.1)?;
        let line = file.lines.get(at.2)?;
        let body = code_line(file, line, cx);
        let action = patch.line.clone().filter(|_| line.kind != Kind::Hunk);
        let Some(action) = action.map(|a| a.on_line(&file.path, line)) else {
            return Some(body);
        };
        let t = Theme::of(cx);
        let note = place_of(&file.path, line);
        let name = SharedString::from(format!("line-{}-{}-{}", at.0, at.1, at.2));
        let hint = div()
            .absolute()
            .right(px(8.))
            .top(px(3.))
            .opacity(0.)
            .group_hover(name.clone(), |s| s.opacity(1.))
            .child(icon(Icon::Chat, 14., t.primary));
        let row = div()
            .id(name.clone())
            .group(name)
            .relative()
            .cursor_pointer()
            .child(body)
            .child(hint)
            .on_click(cx.listener(move |this, _, window, cx| {
                Ask::cover(&this.here, cx.entity(), action.clone(), Some(note.clone()), window, cx);
            }));
        Some(row.into_any_element())
    }

    pub(super) fn patch_mark(&self, block: usize, mark: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let page = self.page.clone()?;
        let Block::Diff(patch) = page.blocks.get(block)? else {
            return None;
        };
        let said = self.patches.said.get(&(block, mark))?;
        Some(self.mark_card((block, mark), patch.marks.get(mark)?, said, cx))
    }

    fn mark_card(&self, at: (usize, usize), mark: &Remark, said: &Said, cx: &Context<Self>) -> AnyElement {
        let t = Theme::of(cx);
        let edge = if mark.draft { color(Tone::Warn, &t) } else { t.border };
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.))
            .child(div().font_weight(FontWeight::MEDIUM).child(mark.by.clone()))
            .child(div().flex_1().text_color(t.faint).child(mark.side.clone()))
            .children(self.some_actions("mark", at.0 * 10_000 + at.1, &mark.actions, 2, true, cx));
        div()
            .my(px(6.))
            .ml(px(76.))
            .mr(px(12.))
            .max_w(px(620.))
            .px(px(12.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(px(10.))
            .border_1()
            .border_color(edge)
            .bg(t.card)
            .child(head)
            .child(message(&format!("mark-{}-{}", at.0, at.1), said, cx))
            .into_any_element()
    }
}

fn place_of(path: &str, line: &Line) -> String {
    let number = line.new.or(line.old).unwrap_or_default();
    format!("{path}:{number}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(seen: &[&str]) -> Page {
        let text = "diff --git a/a b/a\n@@ -1 +1 @@\n-old\n+new\ndiff --git a/b b/b\n@@ -1 +1 @@\n-x\n+y\n";
        let mark = Remark {
            path: "a".into(),
            line: 1,
            ..Remark::default()
        };
        let patch = Patch {
            text: text.into(),
            marks: vec![mark],
            seen: seen.iter().map(|p| (*p).to_owned()).collect(),
            ..Patch::default()
        };
        Page {
            blocks: vec![Block::Diff(patch)],
            ..Page::default()
        }
    }

    fn spots(all: &mut Patches, page: &Page) -> Vec<Spot> {
        patches(page).flat_map(|p| all.spots(0, p)).collect()
    }

    #[test]
    fn a_note_follows_its_line_and_a_file_that_was_viewed_closes() {
        let mut all = Patches::default();
        let (fresh, viewed) = (page(&[]), page(&["b"]));
        let open = spots(&mut all, &fresh);
        assert_eq!(
            open[..5],
            [
                Spot::File(0, 0),
                Spot::Line(0, 0, 0),
                Spot::Line(0, 0, 1),
                Spot::Line(0, 0, 2),
                Spot::Mark(0, 0)
            ]
        );
        assert_eq!(open.len(), 9);
        all.turned.insert("b".into());
        assert_eq!(spots(&mut all, &fresh).len(), 6);
        all.turn(Some(&fresh), &viewed);
        assert_eq!(spots(&mut all, &viewed).len(), 6);
        all.turned.insert("b".into());
        assert_eq!(spots(&mut all, &viewed).len(), 9);
    }
}
