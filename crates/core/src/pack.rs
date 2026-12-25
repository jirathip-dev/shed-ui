use crate::Entry;
use crate::face::Face;

const MARK: &str = "!/";

/// The path of a file inside an archive.
#[must_use]
pub fn inside(pack: &str, name: &str) -> String {
    format!("{pack}{MARK}{name}")
}

/// The archive of a path and the place in it. An archive itself has an empty place.
#[must_use]
pub fn split(path: &str) -> Option<(&str, &str)> {
    let (pack, name) = path.split_once(MARK).unwrap_or((path, ""));
    (Face::of(pack) == Face::Pack).then_some((pack, name))
}

/// What the archive tool has to be told to mean exactly this name.
#[must_use]
pub fn exact(name: &str) -> String {
    let mut out = String::new();
    for letter in name.chars() {
        if matches!(letter, '*' | '?' | '[' | ']' | '\\') {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

/// What an archive with these names holds directly at a place in it, folders first.
#[must_use]
pub fn level(pack: &str, names: &str, at: &str) -> Vec<Entry> {
    let at = at.trim_end_matches('/');
    let start = if at.is_empty() { String::new() } else { format!("{at}/") };
    let mut out = std::collections::BTreeMap::new();
    for line in names.lines() {
        let Some(rest) = line.strip_prefix("./").unwrap_or(line).strip_prefix(&start) else {
            continue;
        };
        let (name, below) = rest
            .split_once('/')
            .map_or((rest, None), |(name, below)| (name, Some(below)));
        if name.is_empty() {
            continue;
        }
        let folder = below.is_some();
        let plain = line.strip_prefix("./").is_none();
        let whole = if plain || folder {
            format!("{start}{name}")
        } else {
            format!("./{start}{name}")
        };
        out.insert(
            (!folder, name.to_lowercase(), name.to_owned()),
            Entry {
                name: name.to_owned(),
                path: inside(pack, &whole),
                folder,
            },
        );
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_leads_into_an_archive() {
        assert_eq!(split("out/a.zip!/in/b.txt"), Some(("out/a.zip", "in/b.txt")));
        assert_eq!(split("out/a.zip"), Some(("out/a.zip", "")));
        assert_eq!(split("notes!/a.txt"), None);
        assert_eq!(split("a.txt"), None);
        assert_eq!(exact("a[1]*.txt"), "a\\[1\\]\\*.txt");
    }

    #[test]
    fn an_archive_is_seen_folder_by_folder() {
        let names = "readme\nin/\nin/b.txt\nin/deep/c.txt\nZ/\n";
        let seen = |at: &str| -> Vec<(String, bool)> {
            let all = level("a.zip", names, at);
            all.into_iter().map(|e| (e.path, e.folder)).collect()
        };
        assert_eq!(
            seen(""),
            [
                ("a.zip!/in".to_owned(), true),
                ("a.zip!/Z".to_owned(), true),
                ("a.zip!/readme".to_owned(), false)
            ]
        );
        assert_eq!(
            seen("in/"),
            [
                ("a.zip!/in/deep".to_owned(), true),
                ("a.zip!/in/b.txt".to_owned(), false)
            ]
        );
        assert_eq!(level("a.tgz", "./\n./x\n", "")[0].path, "a.tgz!/./x");
    }
}
