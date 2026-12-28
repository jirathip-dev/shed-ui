use gpui::{Action, App, Hsla};
use shed_ui_core::menu::{MAIN, SETTINGS};
use shed_ui_core::page::Stop;
use shed_ui_core::{Hit, Thread, fmt};
use shed_ui_kit::{Icon, Theme};

use super::Finder;
use crate::base::feature::{Key, keys, offers, pages, panels};
use crate::base::here::{Here, View};
use crate::base::keys::{current, shown};
use crate::base::letting::{Letting, letting};
use crate::base::look::stand_look;
use crate::base::stops::glyph_icon;
use crate::base::text::now;

const LONG: usize = 60;

#[derive(Clone)]
pub(super) enum Pick {
    Do(fn() -> Box<dyn Action>),
    Panel(&'static str),
    Show(View),
    Said(String, u64),
    Run(String),
    Start(String),
}

/// One thing that was found, under the heading of its part.
#[derive(Clone)]
pub struct Row {
    pub part: &'static str,
    pub icon: Icon,
    pub color: Option<Hsla>,
    pub lead: String,
    pub name: String,
    pub about: String,
    pub side: String,
    pub(super) pick: Pick,
}

impl Row {
    fn new(part: &'static str, icon: Icon, name: impl Into<String>, pick: Pick) -> Self {
        Self {
            part,
            icon,
            color: None,
            lead: String::new(),
            name: name.into(),
            about: String::new(),
            side: String::new(),
            pick,
        }
    }
}

pub(super) fn hit(query: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| text.contains(w))
}

impl Row {
    pub(super) fn key(&self) -> String {
        match &self.pick {
            Pick::Do(action) => format!("do/{}", action().name()),
            Pick::Panel(id) => format!("panel/{id}"),
            Pick::Show(view) => format!("show/{view:?}"),
            Pick::Said(thread, item) => format!("said/{thread}/{item}"),
            Pick::Run(name) => format!("run/{name}"),
            Pick::Start(_) => "start".to_owned(),
        }
    }

    pub(super) const fn starts(&self) -> bool {
        matches!(self.pick, Pick::Start(_))
    }

    pub(super) fn open(&self) -> bool {
        match &self.pick {
            Pick::Do(action) => letting(action().name()) == Letting::Return,
            Pick::Said(..) | Pick::Run(_) => false,
            Pick::Panel(_) | Pick::Show(_) | Pick::Start(_) => true,
        }
    }
}

fn project(here: &Here, thread: &Thread) -> String {
    let known = thread.project.as_deref().and_then(|id| here.project(id));
    known.map_or_else(|| fmt::folder_name(&thread.cwd).to_owned(), |p| p.name.clone())
}

fn thread_row(here: &Here, thread: &Thread, t: &Theme) -> Row {
    let (icon, color) = stand_look(thread.stand().0, t);
    let pick = Pick::Show(View::Thread(thread.id.clone()));
    Row {
        color: Some(color),
        lead: project(here, thread),
        about: thread.found(now()),
        ..Row::new("Threads", icon, thread.title.clone(), pick)
    }
}

fn threads(here: &Here, query: &str, limit: usize, t: &Theme) -> Vec<Row> {
    if query.is_empty() {
        let last = here.recent(limit).into_iter();
        return last.map(|x| thread_row(here, x, t)).collect();
    }
    let s = &here.sections;
    let all = s.open.iter().chain(&s.working).chain(&s.snoozed).chain(&s.settled);
    let words = |x: &Thread| {
        let branch = x.branch.as_deref().unwrap_or_default();
        format!("{} {branch} {}", x.title, project(here, x))
    };
    let named = |x: &&Thread| hit(query, &words(x));
    all.filter(named).take(limit).map(|x| thread_row(here, x, t)).collect()
}

fn actions(here: &Here, query: &str) -> Vec<Row> {
    let (thread, place) = (here.thread_id().is_some(), here.place().is_some());
    let known = keys(here.features);
    let side = |fits: &dyn Fn(&Key) -> bool| {
        let key = known.iter().find(|k| fits(k));
        key.map_or_default(|k| shown(current(k, &here.prefs.keys)))
    };
    let own = offers(here.features);
    let listed = |action: &dyn Action| letting(action.name()) != Letting::Never;
    let offered = own
        .iter()
        .filter(|o| (thread || !o.needs_thread) && listed(&*(o.action)()));
    let offered = offered.map(|o| {
        let row = Row::new("Do", o.icon, o.name, Pick::Do(o.action));
        let name = (o.action)().name();
        let side = side(&|k| (k.action)().name() == name);
        (o.rank, Row { side, ..row })
    });
    let mut all: Vec<(u8, Row)> = offered.collect();
    let beside = panels(here.features).into_iter();
    for panel in beside.filter(|p| thread || place && !p.needs_thread) {
        let name = format!("Show {}", panel.name.to_lowercase());
        let row = Row::new("Do", panel.icon, name, Pick::Panel(panel.id));
        let side = side(&|k| k.id == panel.id);
        all.push((2, Row { side, ..row }));
    }
    for script in here.scripts() {
        let name = format!("Run {}", script.name);
        all.push((5, Row::new("Do", Icon::Play, name, Pick::Run(script.name))));
    }
    let offered: Vec<&str> = own.iter().map(|o| (o.action)().name()).collect();
    let rest = known.iter().filter(|k| {
        let elsewhere = ["pulls", "save", "usage"].contains(&k.id) || k.id.starts_with("script-");
        let action = (k.action)();
        !query.is_empty() && !elsewhere && listed(&*action) && !offered.contains(&action.name())
    });
    let rest = rest.map(|key| {
        let side = shown(current(key, &here.prefs.keys));
        let row = Row::new("Do", Icon::Keys, key.name, Pick::Do(key.action));
        (u8::MAX, Row { side, ..row })
    });
    all.extend(rest);
    all.sort_by_key(|(rank, _)| *rank);
    let all = all.into_iter().map(|(_, row)| row);
    all.filter(|row| hit(query, &row.name)).collect()
}

fn places(here: &Here, query: &str) -> Vec<Row> {
    let more = SETTINGS
        .iter()
        .chain(pages(here.features))
        .filter(|_| !query.is_empty());
    let fits = |s: &&Stop| hit(query, &format!("{} {}", s.group, s.name));
    let row = |s: &Stop| {
        let icon = glyph_icon(s.glyph).unwrap_or(Icon::File);
        let row = Row::new("Go to", icon, s.name, Pick::Show(View::Page(s.place.into())));
        let side = if s.group.is_empty() { "" } else { "Settings" };
        Row {
            side: side.into(),
            ..row
        }
    };
    MAIN.iter().chain(more).filter(fits).map(row).collect()
}

fn projects(here: &Here, query: &str, limit: usize) -> Vec<Row> {
    let all = here.snap.choices().filter(|p| hit(query, &p.name)).take(limit);
    let row = |p: &shed_ui_core::Project| {
        let to = Pick::Show(View::Draft(Some(p.id.clone())));
        Row::new("New thread in", Icon::Folder, p.name.clone(), to)
    };
    all.map(row).collect()
}

fn said(here: &Here, hits: &[Hit]) -> Vec<Row> {
    let row = |hit: &Hit| {
        let thread = here.snap.threads.iter().find(|t| t.id == hit.thread)?;
        let pick = Pick::Said(hit.thread.clone(), hit.item);
        let row = Row::new("In messages", Icon::Chat, thread.title.clone(), pick);
        Some(Row {
            lead: project(here, thread),
            about: hit.text.clone(),
            ..row
        })
    };
    hits.iter().filter_map(row).collect()
}

fn start(query: &str) -> Option<Row> {
    let words = query.trim();
    if words.is_empty() {
        return None;
    }
    let mut brief: String = words.chars().take(LONG).collect();
    if brief.len() < words.len() {
        brief.push('…');
    }
    let name = format!("Start a thread about “{brief}”");
    Some(Row::new("Do", Icon::Plus, name, Pick::Start(words.to_owned())))
}

impl Finder {
    pub(super) fn rows(&self, query: &str, cx: &App) -> Vec<Row> {
        let (here, t) = (self.here.read(cx), Theme::of(cx));
        let limit = if query.is_empty() { 6 } else { 20 };
        let mut out = threads(here, query, limit, &t);
        out.extend(said(here, if query.is_empty() { &[] } else { &self.said }));
        out.extend(actions(here, query));
        out.extend(start(query));
        out.extend(places(here, query));
        out.extend(projects(here, query, limit));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_match_in_any_order() {
        assert!(hit("page fix", "Fix the login page"));
        assert!(hit("", "anything"));
        assert!(!hit("fix logout", "Fix the login page"));
    }

    #[test]
    fn a_message_and_a_script_wait_to_be_chosen() {
        let row = |pick| Row::new("", Icon::Plus, "", pick);
        let new = start("  sign in ").unwrap();
        assert_eq!(new.name, "Start a thread about “sign in”");
        assert!(new.open() && new.starts() && row(Pick::Show(View::Home)).open());
        assert!(!row(Pick::Said("a".into(), 1)).open() && !row(Pick::Run("deploy".into())).open());
        assert!(start("  ").is_none());
    }
}
