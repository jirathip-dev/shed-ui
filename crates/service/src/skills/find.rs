use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::Path;

const FOLDERS: [&str; 4] = [
    ".claude/skills",
    ".agents/skills",
    ".codex/skills",
    ".codex/skills/.system",
];
const MOST: u64 = 64_000;

/// A skill in a folder that agents look in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Skill {
    pub name: String,
    /// What its folder is called, which can differ from its name.
    pub folder: String,
    pub about: String,
}

/// The skills under `root`, a home or a project folder.
pub fn within(root: &Path) -> BTreeSet<Skill> {
    let entries = FOLDERS.iter().filter_map(|f| std::fs::read_dir(root.join(f)).ok());
    entries.flatten().flatten().filter_map(|e| read(&e.path())).collect()
}

fn read(folder: &Path) -> Option<Skill> {
    let file = std::fs::File::open(folder.join("SKILL.md")).ok()?;
    let mut bytes = Vec::new();
    file.take(MOST).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let folder = folder.file_name()?.to_str()?.to_owned();
    Some(Skill {
        name: value(&text, "name").unwrap_or_else(|| folder.clone()),
        about: value(&text, "description").unwrap_or_default(),
        folder,
    })
}

fn value(text: &str, key: &str) -> Option<String> {
    let mut lines = text.lines();
    lines.next().filter(|l| l.trim_end() == "---")?;
    let mut lines = lines.take_while(|l| l.trim_end() != "---").skip_while(|l| {
        let rest = l.strip_prefix(key);
        !rest.is_some_and(|r| r.starts_with(':'))
    });
    let first = lines.next()?.split_once(':')?.1.trim();
    let first = if first.starts_with(['>', '|']) { "" } else { first };
    let more = lines.take_while(|l| l.starts_with([' ', '\t'])).map(str::trim);
    let whole = std::iter::once(first).chain(more).filter(|l| !l.is_empty());
    let whole = whole.collect::<Vec<_>>().join(" ");
    let bare = ['"', '\'']
        .iter()
        .find_map(|q| whole.strip_prefix(*q)?.strip_suffix(*q));
    Some(bare.unwrap_or(&whole).to_owned()).filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::value;

    #[test]
    fn a_value_is_read_from_the_head_only_in_one_line_or_several() {
        let text = "---\nname: \"tidy\"\ndescription: >-\n  Puts things\n  in order.\nother: 1\n---\nlicense: no\n";
        assert_eq!(value(text, "name").as_deref(), Some("tidy"));
        assert_eq!(value(text, "description").as_deref(), Some("Puts things in order."));
        assert_eq!((value(text, "license"), value("name: x\n", "name")), (None, None));
    }
}
