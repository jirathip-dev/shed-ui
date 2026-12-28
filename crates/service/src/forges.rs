use std::path::Path;

use shed_ui_core::mention::FAR_LINK;
use shed_ui_forge::{Forge, Site, git, number_in, text};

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
                "This project's remote is on no site that shed-ui knows. Add it under Settings, Projects, Sites."
                    .into(),
            )
        })
    }

    /// The page for a link to a pull request or an issue of one of the projects.
    pub fn place_of(&self, link: &str) -> Option<String> {
        if let Some(far) = link.strip_prefix(FAR_LINK) {
            return Some(format!("far/{far}"));
        }
        let sites = self.sites();
        self.places().into_iter().find_map(|p| {
            let web = shed_ui_forge::web(Path::new(&p.path), &sites)?;
            let page = shed_ui_forge::page_in(&web, link)?;
            let (kind, rest) = page.split_once('/')?;
            Some(format!("{kind}/{}/{rest}", p.id))
        })
    }

    /// The site and the number of the issue that a number or a link names.
    pub fn issue_of(&self, project: &str, said: &str) -> Result<(Box<dyn Forge>, u64), Error> {
        let said = said.trim();
        let number = number_in(said.trim_start_matches('#'));
        let number = number.ok_or_else(|| crate::gone::no_issue(said, "There is no such issue"))?;
        let forge = self.forge_at(Path::new(&self.project_at(project)?.path))?;
        if said.contains("://") && text(&forge.issue(number)?, "/url").trim_end_matches('/') != said {
            return fail("That issue belongs to another project");
        }
        Ok((forge, number))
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
