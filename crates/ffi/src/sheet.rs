use shed_ui_core::graph::Graph;
use shed_ui_core::menu;
use shed_ui_core::page::{self, Page};
use shed_ui_core::{Action, Bar, Glyph, Tab, Tag, Tone};

use crate::leaf::{FileRuns, leaves};

/// A page of the service, under names Swift can tell from a message's blocks and a thread's rows.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Sheet {
    pub title: String,
    pub about: String,
    pub tabs: Vec<Tab>,
    pub actions: Vec<Action>,
    pub parts: Vec<Part>,
    pub refresh: u32,
}

/// One part of a [`Sheet`].
#[derive(Debug, Clone, uniffi::Enum)]
pub enum Part {
    Section {
        title: String,
        about: String,
    },
    Fact {
        fact: Fact,
    },
    Markdown {
        text: String,
    },
    Code {
        text: String,
    },
    Bars {
        title: String,
        bars: Vec<Bar>,
    },
    Chart {
        chart: Graph,
    },
    Diff {
        files: Vec<FileRuns>,
        line: Option<Action>,
        file: Option<Action>,
    },
    Empty {
        text: String,
    },
}

/// A line that says something and may lead somewhere.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Fact {
    pub glyph: Glyph,
    pub tone: Tone,
    pub title: String,
    pub about: String,
    pub side: String,
    pub tags: Vec<Tag>,
    pub place: Option<String>,
    pub thread: Option<String>,
    pub link: Option<String>,
    pub meter: Option<u32>,
    /// The agent it is about, whose icon stands instead of the glyph.
    pub agent: Option<String>,
    pub actions: Vec<Action>,
}

/// A page the menus offer.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Stop {
    pub group: String,
    pub name: String,
    /// What it is for, in one line.
    pub about: String,
    pub glyph: Glyph,
    pub place: String,
}

impl From<&page::Stop> for Stop {
    fn from(stop: &page::Stop) -> Self {
        Self {
            group: stop.group.to_owned(),
            name: stop.name.to_owned(),
            about: stop.about.to_owned(),
            glyph: stop.glyph,
            place: stop.place.to_owned(),
        }
    }
}

impl From<page::Row> for Fact {
    fn from(row: page::Row) -> Self {
        Self {
            glyph: row.glyph,
            tone: row.tone,
            title: row.title,
            about: row.about,
            side: row.side,
            tags: row.tags,
            place: row.place,
            thread: row.thread,
            link: row.link,
            meter: row.meter,
            agent: row.agent,
            actions: row.actions,
        }
    }
}

impl From<page::Block> for Part {
    fn from(block: page::Block) -> Self {
        match block {
            page::Block::Section { title, about } => Self::Section { title, about },
            page::Block::Row(row) => Self::Fact { fact: row.into() },
            page::Block::Markdown { text } => Self::Markdown { text },
            page::Block::Code { text } => Self::Code { text },
            page::Block::Bars { title, bars } => Self::Bars { title, bars },
            page::Block::Chart(chart) => Self::Chart { chart },
            page::Block::Diff(patch) => Self::Diff {
                files: leaves(&patch),
                line: patch.line,
                file: patch.file,
            },
            page::Block::Empty { text } => Self::Empty { text },
        }
    }
}

impl From<Page> for Sheet {
    fn from(page: Page) -> Self {
        Self {
            title: page.title,
            about: page.about,
            tabs: page.tabs,
            actions: page.actions,
            parts: page.blocks.into_iter().map(Part::from).collect(),
            refresh: page.refresh,
        }
    }
}

/// The settings the service holds, or the pages beside the threads, in menu order.
#[uniffi::export]
#[must_use]
pub fn stops(settings: bool) -> Vec<Stop> {
    let all = if settings { &menu::SETTINGS } else { &menu::MAIN };
    all.iter().map(Into::into).collect()
}

/// The pages that fit a search, also those under More and those that share an entry. The group says where each is.
#[uniffi::export]
#[must_use]
pub fn find_stops(query: &str) -> Vec<Stop> {
    let stop = |found: menu::Found| Stop {
        group: found.within.to_owned(),
        name: found.name.to_owned(),
        about: found.about.to_owned(),
        glyph: found.glyph,
        place: found.place.to_owned(),
    };
    menu::find(query).into_iter().map(stop).collect()
}
