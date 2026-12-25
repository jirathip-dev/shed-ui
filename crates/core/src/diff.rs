const ALIKE_LIMIT: usize = 4_000_000;

/// One file of a unified diff.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub note: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    pub lines: Vec<Line>,
}

/// One line of a file's diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

/// What a diff line does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Hunk,
    Same,
    Added,
    Removed,
}

fn start(range: &str) -> u32 {
    let digits = range
        .trim_start_matches(['-', '+'])
        .split(',')
        .next()
        .unwrap_or_default();
    digits.parse().unwrap_or(1)
}

fn header_path(rest: &str) -> String {
    rest.rsplit_once(" b/")
        .map_or(rest, |(_, b)| b)
        .trim_matches('"')
        .to_owned()
}

fn note(raw: &str) -> Option<String> {
    if let Some(from) = raw.strip_prefix("rename from ") {
        return Some(format!("Renamed from {from}"));
    }
    let known = [
        ("new file", "New file"),
        ("deleted file", "Deleted"),
        ("Binary files", "Binary file"),
    ];
    let found = known.iter().find(|(start, _)| raw.starts_with(start));
    found.map(|(_, note)| (*note).to_owned())
}

/// Split `git diff` output into files.
#[must_use]
pub fn parse(text: &str) -> Vec<File> {
    let mut files: Vec<File> = Vec::new();
    let (mut old, mut new) = (0_u32, 0_u32);
    let mut in_hunk = false;
    for raw in text.lines() {
        if let Some(rest) = raw.strip_prefix("diff --git ") {
            files.push(File {
                path: header_path(rest),
                ..File::default()
            });
            in_hunk = false;
            continue;
        }
        let Some(file) = files.last_mut() else { continue };
        if raw.starts_with("@@ ") {
            let mut words = raw.split(' ').skip(1);
            old = start(words.next().unwrap_or_default());
            new = start(words.next().unwrap_or_default());
            in_hunk = true;
            file.lines.push(Line {
                kind: Kind::Hunk,
                old: None,
                new: None,
                text: raw.to_owned(),
            });
            continue;
        }
        if !in_hunk {
            if let Some(note) = note(raw) {
                file.note = Some(note);
            }
            continue;
        }
        let (kind, body) = match raw.split_at_checked(1) {
            Some(("+", body)) => (Kind::Added, body),
            Some(("-", body)) => (Kind::Removed, body),
            Some((" ", body)) => (Kind::Same, body),
            None => (Kind::Same, ""),
            Some(_) => continue,
        };
        let line = Line {
            kind,
            old: (kind != Kind::Added).then_some(old),
            new: (kind != Kind::Removed).then_some(new),
            text: body.to_owned(),
        };
        if line.old.is_some() {
            old = old.saturating_add(1);
        }
        if line.new.is_some() {
            new = new.saturating_add(1);
        }
        match kind {
            Kind::Added => file.additions = file.additions.saturating_add(1),
            Kind::Removed => file.deletions = file.deletions.saturating_add(1),
            Kind::Same | Kind::Hunk => {}
        }
        file.lines.push(line);
    }
    files
}

fn bare(line: &Line) -> String {
    line.text.split_whitespace().collect()
}

fn alike(old: &[Line], new: &[Line]) -> Vec<(usize, usize)> {
    if old.len().saturating_mul(new.len()) > ALIKE_LIMIT {
        return Vec::new();
    }
    let (a, b): (Vec<String>, Vec<String>) = (old.iter().map(bare).collect(), new.iter().map(bare).collect());
    let mut best: Vec<Vec<u32>> = vec![vec![0; b.len() + 1]; a.len() + 1];
    let get = |best: &[Vec<u32>], i: usize, j: usize| best.get(i).and_then(|r| r.get(j)).copied().unwrap_or(0);
    for (i, x) in a.iter().enumerate().rev() {
        for (j, y) in b.iter().enumerate().rev() {
            let most = if x == y {
                get(&best, i + 1, j + 1) + 1
            } else {
                get(&best, i + 1, j).max(get(&best, i, j + 1))
            };
            if let Some(cell) = best.get_mut(i).and_then(|r| r.get_mut(j)) {
                *cell = most;
            }
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while let (Some(x), Some(y)) = (a.get(i), b.get(j)) {
        if x == y {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if get(&best, i + 1, j) >= get(&best, i, j + 1) {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

fn settle(old: &mut Vec<Line>, new: &mut Vec<Line>, out: &mut Vec<Line>) {
    let (mut i, mut j) = (0, 0);
    for (x, y) in alike(old, new) {
        out.extend_from_slice(old.get(i..x).unwrap_or_default());
        out.extend_from_slice(new.get(j..y).unwrap_or_default());
        out.extend(old.get(x).zip(new.get(y)).map(|(a, b)| Line {
            kind: Kind::Same,
            old: a.old,
            ..b.clone()
        }));
        (i, j) = (x + 1, y + 1);
    }
    out.extend_from_slice(old.get(i..).unwrap_or_default());
    out.extend_from_slice(new.get(j..).unwrap_or_default());
    old.clear();
    new.clear();
}

fn calm_file(mut file: File) -> Option<File> {
    if file.lines.is_empty() {
        return Some(file);
    }
    let (mut old, mut new, mut lines) = (Vec::new(), Vec::new(), Vec::new());
    for line in std::mem::take(&mut file.lines) {
        match line.kind {
            Kind::Removed => old.push(line),
            Kind::Added => new.push(line),
            Kind::Same | Kind::Hunk => {
                settle(&mut old, &mut new, &mut lines);
                lines.push(line);
            }
        }
    }
    settle(&mut old, &mut new, &mut lines);
    let changed = |l: &Line| matches!(l.kind, Kind::Added | Kind::Removed);
    let hunks = lines.chunk_by(|_, next| next.kind != Kind::Hunk);
    file.lines = hunks.filter(|h| h.iter().any(changed)).flatten().cloned().collect();
    let count = |kind| u32::try_from(file.lines.iter().filter(|l| l.kind == kind).count()).unwrap_or(u32::MAX);
    (file.additions, file.deletions) = (count(Kind::Added), count(Kind::Removed));
    (file.note.is_some() || !file.lines.is_empty()).then_some(file)
}

/// The same changes without those that only move white space.
#[must_use]
pub fn calm(files: Vec<File>) -> Vec<File> {
    files.into_iter().filter_map(calm_file).collect()
}

/// The lines of a replaced text: what both share at the ends, then the removed and added middle.
#[must_use]
pub fn replaced(before: &str, after: &str) -> Vec<Line> {
    let (a, b): (Vec<&str>, Vec<&str>) = (before.lines().collect(), after.lines().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let room = a.len().min(b.len()).saturating_sub(head);
    let tail = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(room)
        .take_while(|(x, y)| x == y)
        .count();
    let make = |kind, text: &&str| Line {
        kind,
        old: None,
        new: None,
        text: (*text).to_owned(),
    };
    let mid = |all: &[&str], kind| -> Vec<Line> {
        let end = all.len().saturating_sub(tail);
        all.get(head..end)
            .unwrap_or_default()
            .iter()
            .map(|t| make(kind, t))
            .collect()
    };
    let mut out: Vec<Line> = a.iter().take(head).map(|t| make(Kind::Same, t)).collect();
    out.extend(mid(&a, Kind::Removed));
    out.extend(mid(&b, Kind::Added));
    out.extend(a.iter().skip(a.len().saturating_sub(tail)).map(|t| make(Kind::Same, t)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -3,3 +3,4 @@ fn x\n same\n-old\n+new\n+--- more\n\ndiff --git a/n b/n\nnew file mode 100644\n--- /dev/null\n+++ b/n\n@@ -0,0 +1 @@\n+hi\n\\ No newline at end of file\n";

    #[test]
    fn files_lines_and_counts_are_read() {
        let files = parse(DIFF);
        assert_eq!(files.len(), 2);
        let a = &files[0];
        assert_eq!((a.path.as_str(), a.additions, a.deletions), ("src/a.rs", 2, 1));
        assert_eq!((a.lines[1].old, a.lines[1].new), (Some(3), Some(3)));
        assert_eq!((a.lines[2].old, a.lines[2].new), (Some(4), None));
        assert_eq!(a.lines[4].text, "--- more");
        assert_eq!(files[1].note.as_deref(), Some("New file"));
        assert_eq!(files[1].lines.len(), 2);
    }

    #[test]
    fn changes_of_white_space_can_be_left_out() {
        let text = "diff --git a/a b/a\n@@ -1,3 +1,4 @@\n-if x {\n-go()\n+if x {\n+  go()\n+  stop()\n }\n\
                    @@ -9 +10 @@\n-end\n+end \ndiff --git a/b b/b\n@@ -1 +1 @@\n-\tz\n+  z\n";
        let files = calm(parse(text));
        assert_eq!(files.len(), 1);
        let a = &files[0];
        assert_eq!((a.additions, a.deletions, a.lines.len()), (1, 0, 5));
        assert_eq!((a.lines[2].old, a.lines[2].new), (Some(2), Some(2)));
        assert_eq!((a.lines[3].kind, a.lines[3].text.as_str()), (Kind::Added, "  stop()"));
    }

    #[test]
    fn a_replacement_keeps_its_shared_ends() {
        let kinds: Vec<Kind> = replaced("a\nb\nc", "a\nx\ny\nc").iter().map(|l| l.kind).collect();
        assert_eq!(kinds, [Kind::Same, Kind::Removed, Kind::Added, Kind::Added, Kind::Same]);
        assert_eq!(replaced("a\na", "a").len(), 2);
    }
}
