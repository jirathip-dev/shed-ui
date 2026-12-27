use std::collections::HashMap;

const ALIKE_LIMIT: usize = 4_000_000;
const UNSEEN: &str = "Not shown";
const BEGUN: &str = "Only the start is shown";
const BINARY: &str = "Binary file";
/// The line under the name of a file whose changes were not sent.
pub const LEFT: &str = "not shown";
/// The line after the changes of a file that were too long to send whole.
pub const CUT: &str = "cut short";

/// One file of a unified diff.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub note: Option<String>,
    /// The service did not send what changed in it.
    pub left: bool,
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

fn unquoted(name: &str) -> String {
    let Some(body) = name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) else {
        return name.to_owned();
    };
    let (mut out, mut rest) = (Vec::new(), body.bytes().peekable());
    while let Some(byte) = rest.next() {
        let next = if byte == b'\\' { rest.next() } else { None };
        out.push(match next {
            None => byte,
            Some(b'a') => 7,
            Some(b'b') => 8,
            Some(b'v') => 11,
            Some(b'f') => 12,
            Some(b'n') => b'\n',
            Some(b't') => b'\t',
            Some(b'r') => b'\r',
            Some(first @ b'0'..=b'7') => {
                let digit = |rest: &mut std::iter::Peekable<_>| rest.next_if(|b| matches!(b, b'0'..=b'7'));
                let more = [digit(&mut rest), digit(&mut rest)].into_iter().flatten();
                more.fold(first - b'0', |sum, d: u8| sum.wrapping_mul(8).wrapping_add(d - b'0'))
            }
            Some(other) => other,
        });
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn header_path(rest: &str) -> String {
    let half = rest.len() / 2;
    let [old, new] = [rest.get(..half), rest.get(half + 1..)].map(|n| unquoted(n.unwrap_or_default()));
    if let (Some(old), Some(new)) = (old.strip_prefix("a/"), new.strip_prefix("b/"))
        && old == new
    {
        return new.to_owned();
    }
    if let Some((_, new)) = rest.rsplit_once(" \"b/") {
        return unquoted(&format!("\"{new}"));
    }
    rest.rsplit_once(" b/")
        .map_or(rest, |(_, b)| b)
        .trim_matches('"')
        .to_owned()
}

fn moved_path(header: &str, from: &str, to: &str) -> Option<String> {
    header.match_indices(' ').find_map(|(at, _)| {
        let (old, new) = header.split_at_checked(at)?;
        let (old, new) = (unquoted(old), unquoted(new.trim_start_matches(' ')));
        let (old, new) = (old.strip_prefix("a/")?, new.strip_prefix("b/")?);
        (old.strip_suffix(from)? == new.strip_suffix(to)?).then(|| new.to_owned())
    })
}

fn note(raw: &str) -> Option<String> {
    if let Some(from) = raw.strip_prefix("rename from ") {
        return Some(format!("Renamed from {}", unquoted(from)));
    }
    let known = [
        ("new file", "New file"),
        ("deleted file", "Deleted"),
        ("Binary files", BINARY),
    ];
    let found = known.iter().find(|(start, _)| raw.starts_with(start));
    found.map(|(_, note)| (*note).to_owned())
}

impl File {
    fn marked(&mut self, raw: &str) -> bool {
        let (alone, after) = match raw {
            LEFT => (UNSEEN, "not shown"),
            CUT => (BEGUN, "only the start is shown"),
            _ => return false,
        };
        let from = self.note.take().filter(|n| n.starts_with("Renamed"));
        self.note = Some(from.map_or_else(|| alone.to_owned(), |from| format!("{from}, {after}")));
        self.left = raw == LEFT;
        true
    }

    fn join(&mut self, more: Self) {
        let either = |note: &str| [&self.note, &more.note].iter().any(|n| n.as_deref() == Some(note));
        let note = if self.left || more.left {
            UNSEEN
        } else if either(BEGUN) {
            BEGUN
        } else if either(BINARY) {
            "Replaced, binary file"
        } else {
            "Replaced"
        };
        self.note = Some(note.to_owned());
        self.left |= more.left;
        self.additions = self.additions.saturating_add(more.additions);
        self.deletions = self.deletions.saturating_add(more.deletions);
        self.lines.extend(more.lines);
    }

    fn told(&mut self, header: &str, from: &mut String, raw: &str) {
        let name = |words: [&str; 2]| words.into_iter().find_map(|w| raw.strip_prefix(w)).map(unquoted);
        if let Some(was) = name(["rename from ", "copy from "]) {
            *from = was;
        }
        if let Some(to) = name(["rename to ", "copy to "]) {
            self.path = moved_path(header, from, &to).unwrap_or(to);
        }
        self.note = note(raw).or(self.note.take());
    }

    fn take(&mut self, kind: Kind, text: &str, old: &mut u32, new: &mut u32) {
        let line = Line {
            kind,
            old: (kind != Kind::Added).then_some(*old),
            new: (kind != Kind::Removed).then_some(*new),
            text: text.to_owned(),
        };
        if line.old.is_some() {
            *old = old.saturating_add(1);
        }
        if line.new.is_some() {
            *new = new.saturating_add(1);
        }
        match kind {
            Kind::Added => self.additions = self.additions.saturating_add(1),
            Kind::Removed => self.deletions = self.deletions.saturating_add(1),
            Kind::Same | Kind::Hunk => {}
        }
        self.lines.push(line);
    }
}

fn joined(all: Vec<File>) -> Vec<File> {
    let (mut files, mut places): (Vec<File>, HashMap<String, usize>) = (Vec::new(), HashMap::new());
    for file in all {
        let place = *places.entry(file.path.clone()).or_insert(files.len());
        match files.get_mut(place) {
            Some(had) => had.join(file),
            None => files.push(file),
        }
    }
    files
}

/// Split `git diff` output into files. Each file is there once, also when git wrote it in two halves.
#[must_use]
pub fn parse(text: &str) -> Vec<File> {
    let mut files: Vec<File> = Vec::new();
    let (mut old, mut new) = (0_u32, 0_u32);
    let (mut header, mut from) = ("", String::new());
    let mut in_hunk = false;
    for raw in text.lines() {
        if let Some(rest) = raw.strip_prefix("diff --git ") {
            files.push(File {
                path: header_path(rest),
                ..File::default()
            });
            (header, in_hunk) = (rest, false);
            continue;
        }
        let Some(file) = files.last_mut() else { continue };
        if file.marked(raw) {
            continue;
        }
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
            file.told(header, &mut from, raw);
            continue;
        }
        let (kind, body) = match raw.split_at_checked(1) {
            Some(("+", body)) => (Kind::Added, body),
            Some(("-", body)) => (Kind::Removed, body),
            Some((" ", body)) => (Kind::Same, body),
            None => (Kind::Same, ""),
            Some(_) => continue,
        };
        file.take(kind, body, &mut old, &mut new);
    }
    joined(files)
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
    calm_but(files, |_| false)
}

/// The same as [`calm`], but a file to `keep` stays as it is when nothing else changed in it.
#[must_use]
pub fn calm_but(files: Vec<File>, keep: impl Fn(&str) -> bool) -> Vec<File> {
    let one = |file: File| {
        let kept = keep(&file.path).then(|| file.clone());
        calm_file(file).or(kept)
    };
    files.into_iter().filter_map(one).collect()
}

/// How many files a view of changes only names.
#[must_use]
pub fn unshown(count: u32) -> String {
    match count {
        1 => "1 file is not shown".into(),
        n => format!("{n} files are not shown"),
    }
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
    fn a_name_is_read_as_the_file_has_it() {
        for (header, path) in [
            ("a/x b/y b/x b/y", "x b/y"),
            ("a/old b/new", "new"),
            (r#""a/say \"\303\251\"\t" "b/say \"\303\251\"\t""#, "say \"\u{e9}\"\t"),
            (r#"a/old "b/a\\b""#, "a\\b"),
            (r#""a/\a\b\v\f\177" "b/\a\b\v\f\177""#, "\u{7}\u{8}\u{b}\u{c}\u{7f}"),
            ("a/\u{e9} b/\u{e9}", "\u{e9}"),
        ] {
            assert_eq!(header_path(header), path);
        }
    }

    #[test]
    fn a_file_that_was_left_out_or_cut_says_so() {
        let text =
            format!("diff --git a/a b/a\n{LEFT}\ndiff --git a/b b/b\nnew file mode 1\n@@ -0,0 +1 @@\n+x\n{CUT}\n");
        let files = calm(parse(&text));
        assert_eq!([files[0].left, files[1].left], [true, false]);
        assert_eq!([1, 2].map(unshown), ["1 file is not shown", "2 files are not shown"]);
        assert_eq!(files[1].note.as_deref(), Some("Only the start is shown"));
        assert_eq!(files[1].lines.len(), 2);
    }

    #[test]
    fn a_renamed_file_has_the_name_that_git_gives_it() {
        let text = "diff --git a/z b/z\n@@ -1 +1 @@\n-a\n+b\ndiff --git a/old b/new b/z\nsimilarity index 100%\n\
                    rename from old\nrename to new b/z\nnot shown\n";
        let files = parse(text);
        let seen: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.left)).collect();
        assert_eq!(seen, [("z", false), ("new b/z", true)]);
        assert_eq!(files[1].note.as_deref(), Some("Renamed from old, not shown"));
        for (header, from, to, path) in [
            ("a/api/old b/api/new", "old", "new", "api/new"),
            ("a/x b/old b/x b/b/new", "old", "b/new", "x b/b/new"),
            (
                r#""a/api/\303\251 b/x" b/api/new"#,
                r#""\303\251 b/x""#,
                "new",
                "api/new",
            ),
            (r#"a/api/old "b/api/\tz""#, "old", r#""\tz""#, "api/\tz"),
            ("old new", "old", "new", "new"),
        ] {
            let text = format!("diff --git {header}\nrename from {from}\nrename to {to}\n");
            assert_eq!(parse(&text)[0].path, path, "{header}");
        }
    }

    #[test]
    fn a_file_in_two_halves_is_there_once() {
        let gone = "diff --git a/q b/q\ndeleted file mode 100644\n@@ -1 +0,0 @@\n-old\n";
        let new = "diff --git a/q b/q\nnew file mode 120000\n@@ -0,0 +1 @@\n+new\n";
        for (end, note, left) in [("", "Replaced", false), (LEFT, UNSEEN, true), (CUT, BEGUN, false)] {
            let files = parse(&format!("{gone}{new}{end}\n"));
            assert_eq!((files.len(), files[0].additions, files[0].deletions), (1, 1, 1));
            assert_eq!((files[0].note.as_deref(), files[0].left), (Some(note), left));
        }
        let binary = "diff --git a/q b/q\nnew file mode 100644\nBinary files /dev/null and b/q differ\n";
        let files = parse(&format!("{gone}{binary}"));
        assert_eq!(
            (files.len(), files[0].note.as_deref()),
            (1, Some("Replaced, binary file"))
        );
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
        let kept = calm_but(parse(text), |path| path == "b");
        assert_eq!((kept.len(), kept[1].additions, &kept[0]), (2, 1, a));
    }

    #[test]
    fn a_replacement_keeps_its_shared_ends() {
        let kinds: Vec<Kind> = replaced("a\nb\nc", "a\nx\ny\nc").iter().map(|l| l.kind).collect();
        assert_eq!(kinds, [Kind::Same, Kind::Removed, Kind::Added, Kind::Added, Kind::Same]);
        assert_eq!(replaced("a\na", "a").len(), 2);
    }
}
