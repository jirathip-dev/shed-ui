use std::path::Path;

use shed_ui_forge::{Forge, Site, git};

use crate::hub::Hub;
use crate::{Error, fail};

impl Hub {
    pub fn sites(&self) -> Vec<Site> {
        self.world().db.get("sites").ok().flatten().unwrap_or_default()
    }

    /// The site that a folder's origin is on, if it is one this service knows.
    pub fn forge_of(&self, dir: &Path) -> Option<Box<dyn Forge>> {
        shed_ui_forge::of(dir, &self.sites(), &self.config.gh)
    }

    pub fn forge_at(&self, dir: &Path) -> Result<Box<dyn Forge>, Error> {
        self.forge_of(dir).ok_or_else(|| {
            Error(
                "This project's remote is on no site that shed-ui knows. Add it under Settings, Source control.".into(),
            )
        })
    }

    /// Push the folder's branch and open a pull request for it. Returns the link.
    pub fn propose(&self, dir: &Path, title: &str, body: &str) -> Result<String, Error> {
        let forge = self.forge_at(dir)?;
        git::push(dir)?;
        let Some(branch) = git::branch(dir) else {
            return fail("Check out a branch first");
        };
        Ok(forge.propose(&branch, title, body)?)
    }
}
