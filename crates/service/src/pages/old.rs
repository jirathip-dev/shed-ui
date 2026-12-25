use shed_ui_core::{Action, Block, Glyph, Outcome, Page, Row, Tone, fmt};

use super::{Args, done, empty, section};
use crate::hub::Hub;
use crate::old::Place;
use crate::{Error, fail, now};

fn count(n: usize) -> String {
    if n == 1 {
        "1 conversation".into()
    } else {
        format!("{n} conversations")
    }
}

/// One folder with conversations.
pub fn row(place: &Place) -> Block {
    let path = place.path.display().to_string();
    let name = place
        .path
        .file_name()
        .map_or_default(|n| n.to_string_lossy().into_owned());
    let last = place.talks.first().map_or(0, |t| t.at);
    let row = Row::new(Glyph::Folder, name)
        .about(&path)
        .side(format!("{} · {}", count(place.talks.len()), fmt::ago(now(), last)))
        .act(Action::new("Take over", "project.takeover").arg("path", &path));
    if place.listed {
        row.tag("Project", Tone::Good).into()
    } else {
        row.into()
    }
}

impl Hub {
    pub(super) fn before_page(&self) -> Result<Page, Error> {
        let places = self.places_before()?;
        let (lively, rest): (Vec<Place>, Vec<Place>) = places.into_iter().partition(Place::lively);
        let mut blocks = Vec::new();
        let mut actions = Vec::new();
        if !lively.is_empty() {
            let all = lively.iter().map(|p| p.talks.len()).sum();
            actions.push(Action::new(format!("Take over {}", count(all)), "project.takeover"));
            let about = "Your projects, and repositories with three conversations or more";
            blocks.push(section("Used often", about));
            blocks.extend(lively.iter().map(row));
        }
        if !rest.is_empty() {
            blocks.push(section("Other folders", ""));
            blocks.extend(rest.iter().map(row));
        }
        if blocks.is_empty() {
            blocks.push(empty("No other conversations in the last 30 days"));
        }
        Ok(Page {
            title: "Earlier conversations".into(),
            about: "What you said to Claude and Codex outside this app in the last 30 days. Each becomes a settled \
                thread with your first message and the latest replies. The original stays where it is."
                .into(),
            back: Some("projects".into()),
            actions,
            blocks,
            ..Page::default()
        })
    }

    pub(super) fn take_before(&self, args: &Args) -> Result<Outcome, Error> {
        let path = args.get("path");
        let wanted = |p: &Place| match path {
            "" => p.lively(),
            path => p.path.display().to_string() == path,
        };
        let mut taken = 0;
        for place in self.places_before()?.iter().filter(|p| wanted(p)) {
            taken += self.take_over(place)?;
        }
        if taken == 0 {
            return fail("There was nothing to take over: no question in them got an answer");
        }
        Ok(done(format!(
            "Took over {}. Find them with the settled threads",
            count(taken)
        )))
    }
}
