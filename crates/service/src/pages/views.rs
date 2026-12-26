use shed_ui_core::place::parted;
use std::cmp::Reverse;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shed_ui_core::{Action, Block, Glyph, Outcome, Page, Project, Row, Tab, Tone};
use shed_ui_forge::{many, number, text, time, yes};

use super::{Args, Doors, done, empty, go, line, pick, switch, unknown};
use crate::hub::Hub;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[],
    acts: &[("view", |hub, verb, args| hub.view_act(verb, args))],
};

const KEPT: &str = "views";
const ORDERS: [(&str, &str); 3] = [
    ("", "Last changed first"),
    ("new", "Newest first"),
    ("old", "Oldest first"),
];

pub type Answers = Vec<(Project, Result<Vec<Value>, Error>)>;

/// A list of pull requests or issues from every project.
pub struct List {
    pub id: &'static str,
    pub title: &'static str,
    pub kinds: &'static [(&'static str, &'static str)],
    pub ask: fn(&Hub, &str) -> Answers,
    pub row: fn(&Project, &Value) -> Row,
    pub drafts: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Filter {
    #[serde(skip_serializing_if = "String::is_empty")]
    words: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    project: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    author: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    label: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    order: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct View {
    name: String,
    place: String,
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Filter {
    fn place(&self, list: &str, kind: &str) -> String {
        let tail = if *self == Self::default() {
            String::new()
        } else {
            serde_json::to_string(self).map_or_default(|f| format!("?{f}"))
        };
        format!("{list}/{kind}{tail}")
    }

    fn fits(&self, project: &Project, item: &Value) -> bool {
        let known = [
            text(item, "/title"),
            text(item, "/headRefName"),
            text(item, "/author/login"),
            format!("#{}", number(item, "/number")),
            text(item, "/key"),
            project.name.clone(),
        ];
        let known = known.join(" ").to_lowercase();
        let label = |l: &Value| same(&text(l, "/name"), &self.label);
        self.words.to_lowercase().split_whitespace().all(|w| known.contains(w))
            && (self.project.is_empty() || self.project == parted(&project.id).0)
            && (self.author.is_empty() || same(&text(item, "/author/login"), self.author.trim_start_matches('@')))
            && (self.label.is_empty() || many(item, "/labels").iter().any(label))
            && !(self.ready && yes(item, "/isDraft"))
    }

    fn sort(&self, found: &mut [(Project, Value)]) {
        match self.order.as_str() {
            "new" => found.sort_by_key(|(_, item)| Reverse(time(item, "/createdAt"))),
            "old" => found.sort_by_key(|(_, item)| time(item, "/createdAt")),
            _ => found.sort_by_key(|(_, item)| Reverse(time(item, "/updatedAt"))),
        }
    }

    fn form(&self, list: &List, kind: &str, projects: Vec<(String, String)>) -> Action {
        let orders = ORDERS.map(|(id, name)| (id.to_owned(), name.to_owned())).to_vec();
        let form = Action::new("Filter", "view.show")
            .arg("list", list.id)
            .arg("kind", kind)
            .input(
                line("words", "Words")
                    .value(&self.words)
                    .hint("Title, branch, person or #number"),
            )
            .input(pick(
                "project",
                "Project",
                Some("Every project"),
                projects,
                Some(&self.project),
            ))
            .input(line("author", "By").value(&self.author))
            .input(line("label", "Label").value(&self.label))
            .input(pick("order", "Order", None, orders, Some(&self.order)));
        if list.drafts {
            form.input(switch("ready", "Leave out drafts", self.ready))
        } else {
            form
        }
    }
}

fn kept_or_not(list: &List, kind: &str, here: &str, kept: bool, narrow: bool) -> Vec<Action> {
    if kept {
        return vec![
            Action::new("Remove view", "view.drop")
                .arg("place", here)
                .arg("list", list.id),
        ];
    }
    if !narrow {
        return Vec::new();
    }
    vec![
        Action::new("Save view", "view.save")
            .arg("place", here)
            .input(line("name", "Name")),
        Action::new("Show all", "view.show")
            .arg("list", list.id)
            .arg("kind", kind),
    ]
}

impl Hub {
    fn views(&self) -> Vec<View> {
        self.world().db.get(KEPT).ok().flatten().unwrap_or_default()
    }

    fn list_tabs(&self, list: &List, kind: &str, filter: &Filter) -> (Vec<Tab>, bool) {
        let here = filter.place(list.id, kind);
        let views = self.views();
        let mine = views
            .into_iter()
            .filter(|v| v.place.starts_with(&format!("{}/", list.id)));
        let mine: Vec<Tab> = mine
            .map(|v| Tab {
                on: v.place == here,
                name: v.name,
                place: v.place,
            })
            .collect();
        let kept = mine.iter().any(|t| t.on);
        let kinds = list.kinds.iter().map(|(id, name)| Tab {
            name: (*name).to_owned(),
            place: if kept {
                format!("{}/{id}", list.id)
            } else {
                filter.place(list.id, id)
            },
            on: !kept && *id == kind,
        });
        (kinds.chain(mine).collect(), kept)
    }

    pub(super) fn list_page(&self, list: &List, rest: &str) -> Page {
        let (kind, tail) = rest.split_once('?').unwrap_or((rest, ""));
        let kind = if kind.is_empty() { "open" } else { kind };
        let filter: Filter = serde_json::from_str(tail).unwrap_or_default();
        let (mut found, mut blocks) = (Vec::new(), Vec::<Block>::new());
        let asked = (list.ask)(self, kind);
        let none = asked.is_empty();
        for (project, items) in asked {
            match items {
                Ok(items) => found.extend(items.into_iter().map(|i| (project.clone(), i))),
                Err(e) => blocks.push(Row::new(Glyph::Alert, &project.name).about(e.0).tone(Tone::Bad).into()),
            }
        }
        let all = found.len();
        found.retain(|(project, item)| filter.fits(project, item));
        filter.sort(&mut found);
        let narrow = filter != Filter::default();
        if none {
            blocks.push(empty(
                "None of your projects is on a site this app knows. Add one under Settings, Source control.",
            ));
        } else if found.is_empty() && blocks.is_empty() {
            blocks.push(empty(if narrow && all > 0 {
                "Nothing fits the filter"
            } else {
                "Nothing here"
            }));
        }
        blocks.extend(found.iter().map(|(project, item)| (list.row)(project, item).into()));
        let here = filter.place(list.id, kind);
        let (tabs, kept) = self.list_tabs(list, kind, &filter);
        let mut actions = vec![filter.form(list, kind, self.project_choices())];
        actions.extend(kept_or_not(list, kind, &here, kept, narrow));
        actions.extend(self.close_several(&found).filter(|_| list.drafts));
        Page {
            title: list.title.into(),
            about: if narrow {
                format!("{} of the {all} last changed", found.len())
            } else {
                String::new()
            },
            tabs,
            actions,
            blocks,
            refresh: 60,
            ..Page::default()
        }
    }

    pub(super) fn view_act(&self, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let mut views = self.views();
        let out = match verb {
            "show" => {
                let get = |key: &str| args.get(key).to_owned();
                let filter = Filter {
                    words: get("words"),
                    project: get("project"),
                    author: get("author"),
                    label: get("label"),
                    order: get("order"),
                    ready: args.on("ready"),
                };
                return Ok(go(filter.place(args.need("list")?, args.need("kind")?)));
            }
            "save" => {
                let (name, place) = (args.need("name")?.to_owned(), args.need("place")?.to_owned());
                let list = |place: &str| place.split_once('/').map(|(list, _)| list.to_owned());
                if list(&place).is_none() {
                    return fail("That is not a list");
                }
                views.retain(|v| !(same(&v.name, &name) && list(&v.place) == list(&place)));
                views.push(View { name, place });
                done("Saved. It is beside the other lists now")
            }
            "drop" => {
                views.retain(|v| v.place != args.get("place"));
                go(format!("{}/open", args.need("list")?))
            }
            _ => return unknown(),
        };
        self.world().db.set(KEPT, &views)?;
        Ok(out)
    }
}
