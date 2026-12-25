use std::path::Path;

use shed_ui_core::mention::FAR_LINK;
use shed_ui_forge::{Forge, Site, git};

use crate::hub::Hub;
use crate::{Error, fail};

impl Hub {
    pub fn sites(&self) -> Vec<Site> {
        self.world().db.get("sites").ok().flatten().unwrap_or_default()
    }

    /// The site that a folder's origin is on, if it is one this service knows.
    pub fn forge_of(&self, dir: &Path) -> Option<Box<dyn Forge>> {
        let mut sites = self.sites();
        for site in &mut sites {
            site.token = site.token.as_ref().and_then(|t| self.opened(t).ok());
        }
        shed_ui_forge::of(dir, &sites, &self.gh())
    }

    pub fn forge_at(&self, dir: &Path) -> Result<Box<dyn Forge>, Error> {
        self.forge_of(dir).ok_or_else(|| {
            Error(
                "This project's remote is on no site that shed-ui knows. Add it under Settings, Source control.".into(),
            )
        })
    }

    /// The page for a link to a pull request or an issue of one of the projects.
    pub fn place_of(&self, link: &str) -> Option<String> {
        if let Some(far) = link.strip_prefix(FAR_LINK) {
            return Some(format!("far/{far}"));
        }
        let sites = self.sites();
        let of_site = self.places().into_iter().find_map(|p| {
            let web = shed_ui_forge::web(Path::new(&p.path), &sites)?;
            let page = shed_ui_forge::page_in(&web, link)?;
            let (kind, rest) = page.split_once('/')?;
            Some(format!("{kind}/{}/{rest}", p.id))
        });
        of_site.or_else(|| {
            let of = |t: shed_ui_forge::track::Tracker| Some((t.key_in(link)?, t.id));
            let (key, tracker) = self.trackers().into_iter().find_map(of)?;
            let group = key.rsplit_once('-').map_or("", |(group, _)| group);
            let mut bound = self.bound().into_iter();
            let at = bound.find(|b| b.tracker == tracker && b.group.eq_ignore_ascii_case(group))?;
            Some(format!("issue/{}/{key}", at.project))
        })
    }

    /// Push the folder's branch and open a pull request for it. Returns the link.
    pub fn propose(&self, dir: &Path, title: &str, body: &str) -> Result<String, Error> {
        let forge = self.forge_at(dir)?;
        let Some(branch) = git::branch(dir) else {
            return fail("Check out a branch first");
        };
        let base = git::base(dir, "").unwrap_or_default();
        if base == branch || base.strip_prefix("origin/") == Some(&branch) {
            return fail(format!(
                "{branch} is what others branch from. Make a branch for this first"
            ));
        }
        git::push(dir)?;
        Ok(forge.propose(&branch, title, body)?)
    }
}
