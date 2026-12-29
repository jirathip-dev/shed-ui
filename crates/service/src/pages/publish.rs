use std::path::Path;

use shed_ui_core::{Action, Input, Outcome, Project, Reply};

use super::{Args, done, line, pick, switch};
use crate::hub::Hub;
use crate::{Error, fail};
use shed_ui_forge::publish::{self, Fresh};
use shed_ui_forge::{KINDS, Site, git};

const GITHUB: &str = "github";

/// Start a project from nothing.
pub fn new() -> Action {
    Action::new("Start a new one", "project.new")
        .input(line("name", "Name").hint("app"))
        .input(line("parent", "Into this folder").value("~/Projects"))
        .input(switch("publish", "Also as a private repository on GitHub", false))
}

fn takes_new(site: &Site) -> bool {
    site.token.is_some() || site.kind == "anvil"
}

fn called(site: &Site) -> String {
    let kind = KINDS
        .iter()
        .find(|(id, _)| *id == site.kind)
        .map_or("", |(_, name)| *name);
    let web = site.web.split_once("://").map_or(site.web.as_str(), |(_, rest)| rest);
    format!("{kind} at {web}")
}

fn plain(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join("-")
}

impl Hub {
    pub(super) fn publish_form(&self, project: &Project) -> Option<Action> {
        let dir = Path::new(&project.path);
        if !git::is_repo(dir) || git::remote(dir).is_some() {
            return None;
        }
        let known = self.sites().into_iter().filter(takes_new);
        let github = (GITHUB.to_owned(), "GitHub".to_owned());
        let known = known.map(|s| (s.id.clone(), called(&s)));
        let sites: Vec<_> = std::iter::once(github).chain(known).collect();
        let others: Vec<&str> = sites.iter().skip(1).map(|(id, _)| id.as_str()).collect();
        let ways = [("https", "HTTPS"), ("ssh", "SSH")].map(|(id, name)| (id.to_owned(), name.to_owned()));
        let way = Input::choice("way", "How git reaches it", ways).only("site", &others);
        let form = Action::new("Publish", "project.publish")
            .arg("id", &project.id)
            .input(pick("site", "Where", None, sites, Some(GITHUB)))
            .input(
                line("name", "Name")
                    .value(plain(&project.name))
                    .hint("app, or team/app for someone else's place"),
            )
            .input(switch("private", "Private", true))
            .input(way);
        Some(form)
    }

    pub(super) fn publish_as(&self, id: &str, args: &Args) -> Result<Outcome, Error> {
        let path = self.world().project(id)?.path.clone();
        let fresh = Fresh {
            name: args.need("name")?,
            private: args.on("private"),
            ssh: args.get("way") == "ssh",
        };
        self.publish(Path::new(&path), args.need("site")?, &fresh)?;
        Ok(done("Published"))
    }

    fn publish(&self, dir: &Path, site: &str, fresh: &Fresh<'_>) -> Result<(), Error> {
        if git::remote(dir).is_some() {
            return fail("This repository has an origin already");
        }
        let Some(branch) = git::branch(dir).filter(|_| git::has_commit(dir)) else {
            return fail("Commit something on a branch first");
        };
        if site == GITHUB {
            publish::create_on_github(dir, &self.gh(), fresh)?;
        } else {
            let Some(site) = self.sites().into_iter().find(|s| s.id == site) else {
                return fail("That site is gone from the settings");
            };
            let token = site.token.as_ref().map(|t| self.opened(t)).transpose()?;
            let site = shed_ui_forge::Site { token, ..site };
            publish::set_origin(dir, &publish::create(&site, fresh, &branch)?)?;
        }
        git::push(dir).map_err(|e| Error(format!("The repository is there now, but pushing to it failed. {e}")))
    }

    /// Make a folder with a repository in it and add it as a project.
    pub fn new_project(&self, name: &str, parent: &Path, publish: bool) -> Result<Reply, Error> {
        let at = publish::start(name, parent)?;
        let reply = self.take_project(&at)?;
        if publish {
            let name = plain(name);
            let fresh = Fresh {
                name: &name,
                private: true,
                ssh: false,
            };
            self.publish(&at, GITHUB, &fresh)
                .map_err(|e| Error(format!("The project is there, but not on GitHub. {e}")))?;
        }
        Ok(reply)
    }
}
