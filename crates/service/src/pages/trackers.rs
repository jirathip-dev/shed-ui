use shed_ui_core::{Action, Block, Glyph, Input, InputKind, Outcome, Page, Project, Row, Tone};
use shed_ui_forge::safe_for_token;
use shed_ui_forge::track::{TRACKERS, Tracker, address};

use super::{Args, Doors, done, empty, go, joined, line, pick, section, sure, unknown};
use crate::hub::Hub;
use crate::trackers::Bound;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[("tracker", |hub, rest| hub.tracker_page(rest))],
    acts: &[("tracker", |hub, verb, args| hub.tracker_act(verb, args))],
};

/// Connect an issue tracker.
pub fn connect() -> Action {
    let kinds = TRACKERS.iter().map(|(id, name)| ((*id).to_owned(), (*name).to_owned()));
    Action::new("Connect a tracker", "tracker.save")
        .input(Input::choice("kind", "Tracker", kinds))
        .input(line("web", "Site, for Jira").hint("team.atlassian.net"))
        .input(line("email", "Email of the account, for Jira"))
        .input(Input::new("token", "API key or token", InputKind::Secret))
}

fn kind_name(kind: &str) -> &'static str {
    TRACKERS
        .iter()
        .find(|(id, _)| *id == kind)
        .map_or("", |(_, name)| *name)
}

fn checked(hub: &Hub, args: &Args, known: &[Tracker]) -> Result<Tracker, Error> {
    let kind = args.need("kind")?;
    let web = address(kind, args.get("web"))?;
    let token = args.need("token")?;
    if !safe_for_token(&web) {
        return fail("A token is only sent over https");
    }
    let token = if kind == "jira" {
        format!("{}:{token}", args.need("email")?)
    } else {
        token.to_owned()
    };
    let mut tracker = Tracker {
        kind: kind.to_owned(),
        web,
        token,
        ..Tracker::default()
    };
    tracker.name = hub.open_tracker(tracker.clone())?.place()?;
    let same = |t: &&Tracker| (&t.kind, &t.web, &t.name) == (&tracker.kind, &tracker.web, &tracker.name);
    let old = known.iter().find(same).map(|t| t.id.clone());
    tracker.id = old.map_or_else(crate::auth::new_id, Ok)?;
    Ok(tracker)
}

impl Hub {
    pub(super) fn tracker_rows(&self) -> Vec<Block> {
        let trackers = self.trackers();
        let row = |t: &Tracker| {
            let remove = sure("Remove", "tracker.remove", "Forget this tracker and its key?").arg("id", &t.id);
            Row::new(Glyph::Issue, &t.name)
                .about(kind_name(&t.kind))
                .tone(Tone::Good)
                .to(format!("tracker/{}", t.id))
                .act(remove)
                .into()
        };
        let title = section(
            "Issue trackers",
            "Where issues come from, besides the sites of the projects",
        );
        let mut out: Vec<Block> = std::iter::once(title).chain(trackers.iter().map(row)).collect();
        if trackers.is_empty() {
            out.push(empty("Connect Linear or Jira to see its issues here"));
        }
        out
    }

    pub(super) fn tracker_page(&self, id: &str) -> Result<Page, Error> {
        let Some(tracker) = self.trackers().into_iter().find(|t| t.id == id) else {
            return fail("That tracker is gone");
        };
        let (bound, projects) = (self.bound(), self.project_choices());
        let name = |id: &str| projects.iter().find(|(p, _)| p == id).map(|(_, n)| n.clone());
        let row = |(key, title): (String, String)| {
            let users = bound.iter().filter(|b| b.tracker == id && b.group == key);
            let users = users.filter_map(|b| name(&b.project));
            let follow = Action::new("Follow in a project", "tracker.follow")
                .arg("tracker", id)
                .arg("group", &key)
                .input(pick("project", "Project", None, projects.clone(), None));
            let row = Row::new(Glyph::Issue, title).about(&key).act(follow);
            users.fold(row, |row, user| row.tag(user, Tone::Info)).into()
        };
        let groups = self.open_tracker(tracker.clone())?.groups()?;
        let mut blocks: Vec<Block> = groups.into_iter().map(row).collect();
        if blocks.is_empty() {
            blocks.push(empty("This account sees no teams or projects"));
        }
        Ok(Page {
            title: tracker.name,
            about: joined([
                kind_name(&tracker.kind).to_owned(),
                "A project here shows the issues of every one it follows".to_owned(),
            ]),
            back: Some("source".into()),
            blocks,
            ..Page::default()
        })
    }

    pub(super) fn follow_rows(&self, project: &Project) -> Vec<Block> {
        let trackers = self.trackers();
        let mine = self.bound().into_iter().filter(|b| b.project == project.id);
        let rows: Vec<Block> = mine
            .filter_map(|b| {
                let tracker = trackers.iter().find(|t| t.id == b.tracker)?;
                let stop = Action::new("Stop following", "tracker.unfollow")
                    .arg("tracker", &b.tracker)
                    .arg("group", &b.group)
                    .arg("project", &b.project);
                let row = Row::new(Glyph::Issue, &b.group).about(&tracker.name).act(stop);
                Some(row.into())
            })
            .collect();
        if trackers.is_empty() {
            return Vec::new();
        }
        let title = section(
            "Issues",
            "Teams and projects of your trackers that belong to this project",
        );
        let none = rows
            .is_empty()
            .then(|| empty("None. Choose them under Settings, Source control"));
        std::iter::once(title).chain(rows).chain(none).collect()
    }

    pub(super) fn tracker_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let mut bound = self.bound();
        match verb {
            "save" => {
                let mut trackers = self.trackers();
                let new = checked(self, args, &trackers)?;
                let place = format!("tracker/{}", new.id);
                trackers.retain(|t| t.id != new.id);
                trackers.push(new);
                self.world().db.set("trackers", &trackers)?;
                return Ok(go(place));
            }
            "remove" => {
                let id = args.need("id")?;
                let mut trackers = self.trackers();
                trackers.retain(|t| t.id != id);
                self.world().db.set("trackers", &trackers)?;
                bound.retain(|b| b.tracker != id);
            }
            "follow" | "unfollow" => {
                let this = Bound {
                    project: args.need("project")?.to_owned(),
                    tracker: args.need("tracker")?.to_owned(),
                    group: args.need("group")?.to_owned(),
                };
                bound.retain(|b| *b != this);
                if verb == "follow" {
                    self.world().project(&this.project)?;
                    if bound
                        .iter()
                        .any(|b| (&b.project, &b.group) == (&this.project, &this.group))
                    {
                        return fail("This project follows another one with the same key already");
                    }
                    bound.push(this);
                }
            }
            _ => return unknown(),
        }
        self.world().db.set("bound", &bound)?;
        Ok(done("Saved"))
    }
}
