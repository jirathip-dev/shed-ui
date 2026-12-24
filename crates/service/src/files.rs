use std::path::{Component, Path, PathBuf};

use shed_ui_core::Entry;

use crate::{Error, fail};

const READ_LIMIT: u64 = 1 << 20;
const RAW_LIMIT: u64 = 20 << 20;

fn inside(root: &Path, path: &str) -> Result<PathBuf, Error> {
    let given = Path::new(path);
    let relative = given.strip_prefix(root).unwrap_or(given);
    if relative
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return fail("That path is outside the thread's folder");
    }
    let root = root.canonicalize()?;
    let at = root.join(relative).canonicalize()?;
    if at.starts_with(&root) {
        Ok(at)
    } else {
        fail("That path is outside the thread's folder")
    }
}

pub fn list(root: &Path, path: &str) -> Result<Vec<Entry>, Error> {
    let at = inside(root, path)?;
    let mut out: Vec<Entry> = std::fs::read_dir(at)?
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let folder = e.path().is_dir();
            let path = Path::new(path).join(&name).display().to_string();
            (name != ".git" && name != ".DS_Store").then_some(Entry { name, path, folder })
        })
        .collect();
    out.sort_by(|a, b| {
        b.folder
            .cmp(&a.folder)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

pub fn read(root: &Path, path: &str) -> Result<String, Error> {
    let at = inside(root, path)?;
    if std::fs::metadata(&at)?.len() > READ_LIMIT {
        return fail("This file is too large to show here");
    }
    String::from_utf8(std::fs::read(at)?).or_else(|_| fail("This file is not text"))
}

/// A file whatever it holds, such as a picture.
pub fn raw(root: &Path, path: &str) -> Result<Vec<u8>, Error> {
    let at = inside(root, path)?;
    if std::fs::metadata(&at)?.len() > RAW_LIMIT {
        return fail("This file is too large to show here");
    }
    Ok(std::fs::read(at)?)
}

/// Replace a text file, unless it changed since it was read.
pub fn save(root: &Path, path: &str, was: &str, text: &str) -> Result<(), Error> {
    if read(root, path)? != was {
        return fail("This file changed on disk since you opened it");
    }
    let at = inside(root, path)?;
    let mode = std::fs::metadata(&at)?.permissions();
    let name = at.file_name().unwrap_or_default().to_string_lossy();
    let part = at.with_file_name(format!(".{name}.shed-ui"));
    std::fs::write(&part, text)?;
    std::fs::set_permissions(&part, mode)?;
    Ok(std::fs::rename(part, at)?)
}

/// The files whose path holds every letter group of `query`, names that start with it first.
pub fn find(files: Vec<String>, query: &str) -> Vec<String> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut hits: Vec<(u8, usize, String)> = files
        .into_iter()
        .filter_map(|path| {
            let low = path.to_lowercase();
            let name = low.rsplit('/').next().unwrap_or(&low);
            let rank = if name.starts_with(&query) {
                0
            } else {
                u8::from(!name.contains(&query)) + 1
            };
            words
                .iter()
                .all(|w| low.contains(w))
                .then_some((rank, path.len(), path))
        })
        .collect();
    hits.sort();
    hits.into_iter().take(50).map(|(_, _, path)| path).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_stays_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "hi").unwrap();
        std::fs::write(dir.path().join("secret"), "no").unwrap();
        std::os::unix::fs::symlink(dir.path().join("secret"), root.join("link")).unwrap();
        assert_eq!(read(&root, "src/a.rs").unwrap(), "hi");
        assert_eq!(read(&root, &root.join("src/a.rs").display().to_string()).unwrap(), "hi");
        for bad in ["../secret", "/etc/hosts", "link", "src/../../secret"] {
            assert!(read(&root, bad).is_err(), "{bad}");
        }
        assert_eq!(list(&root, "").unwrap()[0].name, "src");
    }

    #[test]
    fn finding_prefers_names_that_start_with_the_query() {
        let files = ["src/remain.rs", "docs/main/x.md", "src/main.rs"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(find(files, "main"), ["src/main.rs", "src/remain.rs", "docs/main/x.md"]);
    }
}
