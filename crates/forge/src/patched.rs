use std::fmt::Write as _;

/// One file of a change, on a site that gives no whole patch.
pub struct Piece {
    pub was: String,
    pub path: String,
    pub status: String,
    /// The hunks; none when the site leaves them out.
    pub hunks: Option<String>,
}

pub(crate) fn quoted(path: &str) -> String {
    let odd = |c: char| c == '"' || c == '\\' || c.is_ascii_control();
    if !path.contains(odd) {
        return path.to_owned();
    }
    let mut out = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii_control() => write!(out, "\\{:03o}", u32::from(c)).unwrap_or_default(),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Piece {
    fn write(&self, out: &mut String) {
        let was = if self.was.is_empty() { &self.path } else { &self.was };
        let [old, new] = [format!("a/{was}"), format!("b/{}", self.path)].map(|p| quoted(&p));
        let added = self.status == "added";
        let gone = matches!(self.status.as_str(), "removed" | "deleted");
        let mut lines = vec![format!("diff --git {old} {new}")];
        if added {
            lines.push("new file mode 100644".into());
        } else if gone {
            lines.push("deleted file mode 100644".into());
        } else if *was != self.path {
            let how = if self.status == "copied" { "copy" } else { "rename" };
            lines.push(format!("{how} from {}", quoted(was)));
            lines.push(format!("{how} to {}", quoted(&self.path)));
        }
        if let Some(hunks) = self.hunks.as_deref().filter(|h| !h.is_empty()) {
            let none = "/dev/null".to_owned();
            lines.push(format!("--- {}", if added { &none } else { &old }));
            lines.push(format!("+++ {}", if gone { &none } else { &new }));
            lines.push(hunks.trim_end_matches('\n').to_owned());
        }
        out.push_str(&lines.join("\n"));
        out.push('\n');
    }
}

/// The patch of a change, as git writes it.
pub fn patch(files: impl Iterator<Item = Piece>) -> String {
    let mut out = String::new();
    for file in files {
        file.write(&mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_of_a_site_become_a_patch_that_git_would_write() {
        let piece = |was: &str, path: &str, status: &str, hunks: Option<&str>| Piece {
            was: was.into(),
            path: path.into(),
            status: status.into(),
            hunks: hunks.map(str::to_owned),
        };
        let all = [
            piece("", "a.txt", "modified", Some("@@ -1 +1 @@\n-a\n+b\n")),
            piece("", "new.txt", "added", Some("@@ -0,0 +1 @@\n+b")),
            piece("old.txt", "moved.txt", "renamed", None),
            piece("", "say \"hi\".txt", "deleted", None),
        ];
        let wanted = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-a\n+b\n\
            diff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+b\n\
            diff --git a/old.txt b/moved.txt\nrename from old.txt\nrename to moved.txt\n\
            diff --git \"a/say \\\"hi\\\".txt\" \"b/say \\\"hi\\\".txt\"\ndeleted file mode 100644\n";
        assert_eq!(patch(all.into_iter()), wanted);
    }
}
