use std::path::Path;

use shed_ui_core::shared::{FILE, Shared};

use crate::hub::Hub;

const LARGEST: u64 = 64 * 1024;
const MOST: usize = 50;

fn read(folder: &Path) -> Option<Shared> {
    let file = folder.join(FILE);
    let about = std::fs::symlink_metadata(&file).ok()?;
    let wrong = |why: String| {
        Some(Shared {
            wrong: Some(why),
            ..Shared::default()
        })
    };
    if !about.is_file() || about.len() > LARGEST {
        return wrong("It is not a plain file of at most 64 KB".into());
    }
    let mut shared: Shared = match std::fs::read(&file).map(|b| serde_json::from_slice(&b)) {
        Ok(Ok(shared)) => shared,
        Ok(Err(e)) => return wrong(e.to_string()),
        Err(e) => return wrong(e.to_string()),
    };
    shared.wrong = None;
    shared
        .scripts
        .retain(|s| !s.name.trim().is_empty() && !s.command.trim().is_empty());
    shared.scripts.truncate(MOST);
    shared.tests.retain(|t| !t.trim().is_empty());
    shared.tests.truncate(MOST);
    for script in &mut shared.scripts {
        script.page = script.page.take().filter(|p| is_page(p));
    }
    Some(shared)
}

/// Whether an address can open beside a thread.
pub fn is_page(address: &str) -> bool {
    address.starts_with("http://") || address.starts_with("https://")
}

impl Hub {
    /// Read a project's shared file again.
    pub fn learn_shared(&self, id: &str) {
        let Ok(project) = self.world().project(id).cloned() else {
            return;
        };
        let shared = read(Path::new(&project.path));
        if shared != project.shared {
            self.change_project(id, |p| p.shared = shared).ok();
        }
    }

    pub fn learn_all_shared(&self) {
        let ids: Vec<String> = self.world().projects.iter().map(|p| p.id.clone()).collect();
        for id in ids {
            self.learn_shared(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_file_is_read_or_says_what_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let said = |text: &str| {
            std::fs::write(dir.path().join(FILE), text).unwrap();
            read(dir.path()).unwrap()
        };
        let good = said(
            r#"{"$schema": "x", "worktree": true, "scripts": [{"name": "Dev", "command": "run", "page": "file:///etc"}, {"name": ""}]}"#,
        );
        assert_eq!(
            (good.worktree, good.scripts.len(), good.wrong.is_none()),
            (Some(true), 1, true)
        );
        assert_eq!(good.scripts[0].page, None);
        assert!(said("{").wrong.is_some());
        std::fs::remove_file(dir.path().join(FILE)).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", dir.path().join(FILE)).unwrap();
        assert!(read(dir.path()).unwrap().wrong.is_some());
        std::fs::remove_file(dir.path().join(FILE)).unwrap();
        assert!(read(dir.path()).is_none());
    }
}
