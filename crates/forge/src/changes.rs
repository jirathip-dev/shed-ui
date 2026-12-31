use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use shed_ui_core::call::DiffScope;
use shed_ui_core::diff::{CUT, LEFT, parse};

use crate::git::{apart, branch, git, head, is_repo, line, tool};
use crate::history::ground;
use crate::patched::quoted;
use crate::{Error, fail};

const LIMIT: usize = 4 << 20;
const FILES: usize = 200;
const WHY: u64 = 1 << 14;
const HEAD: &[u8] = b"diff --git ";
const DIFF: [&str; 11] = [
    "-c",
    "core.quotePath=false",
    "diff",
    "--no-color",
    "--no-ext-diff",
    "--no-relative",
    "--submodule=short",
    "--ignore-submodules=untracked",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--find-renames",
];

fn read(dir: &Path, args: &[&str], input: Stdio, most: usize) -> Result<(Vec<u8>, bool), Error> {
    let args = [&DIFF[..], args].concat();
    let mut child = tool(dir, "git", &args)
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut said = child.stderr.take();
    let why = std::thread::spawn(move || {
        let mut why = Vec::new();
        if let Some(said) = said.as_mut() {
            said.take(WHY).read_to_end(&mut why).ok();
            std::io::copy(said, &mut std::io::sink()).ok();
        }
        String::from_utf8_lossy(&why).trim().to_owned()
    });
    let (mut out, mut bytes) = (child.stdout.take(), Vec::new());
    let room = u64::try_from(most).unwrap_or(u64::MAX).saturating_add(1);
    let read = out.as_mut().map(|o| o.take(room).read_to_end(&mut bytes)).transpose();
    let whole = bytes.len() <= most;
    if !whole || read.is_err() {
        child.kill().ok();
    }
    drop(out);
    let done = child.wait()?;
    let why = why.join().unwrap_or_default();
    read?;
    if whole && !matches!(done.code(), Some(0 | 1)) {
        return fail(format!("git: {why}"));
    }
    bytes.truncate(most);
    Ok((bytes, whole))
}

struct New {
    top: PathBuf,
    names: Vec<String>,
}

impl New {
    fn of(dir: &Path, leave: &[String]) -> Result<Self, Error> {
        let leave = apart(leave);
        let args = [
            "ls-files",
            "--others",
            "--exclude-standard",
            "--full-name",
            "-z",
            "--",
            ".",
        ];
        let args: Vec<&str> = args.into_iter().chain(leave.iter().map(String::as_str)).collect();
        let names = git(dir, &args)?;
        let names = names.split('\0').filter(|n| !n.is_empty()).map(str::to_owned);
        let top = line(dir, &["rev-parse", "--show-toplevel"]).map_or_else(|| dir.to_owned(), PathBuf::from);
        Ok(Self {
            top,
            names: names.collect(),
        })
    }

    fn read(&self, name: &str, most: usize) -> Result<(Vec<u8>, bool), Error> {
        if let Some(repo) = name.strip_suffix('/') {
            let mut out = heading(None, repo) + "new file mode 160000\n";
            if let Some(at) = line(&self.top.join(repo), &["rev-parse", "--verify", "-q", "HEAD"]) {
                out.extend(["@@ -0,0 +1 @@\n+Subproject commit ", &at, "\n"]);
            }
            return Ok((out.into_bytes(), true));
        }
        let input = if name == "-" {
            File::open(self.top.join(name))?.into()
        } else {
            Stdio::null()
        };
        read(&self.top, &["--no-index", "--", "/dev/null", name], input, most)
    }
}

struct Entry {
    was: Option<String>,
    path: String,
}

fn entries(dir: &Path, against: &str) -> Result<Vec<Entry>, Error> {
    let out = git(dir, &[&DIFF[..], &["--name-status", "-z", against]].concat())?;
    let (mut words, mut all) = (out.split('\0'), Vec::new());
    while let (Some(how), Some(first)) = (words.next(), words.next()) {
        let next = if how.starts_with(['R', 'C']) {
            words.next()
        } else {
            None
        };
        all.push(Entry {
            was: next.map(|_| first.to_owned()),
            path: next.unwrap_or(first).to_owned(),
        });
    }
    Ok(all)
}

fn heading(was: Option<&str>, path: &str) -> String {
    let [old, new] = [("a", was.unwrap_or(path)), ("b", path)].map(|(side, p)| quoted(&format!("{side}/{p}")));
    let moved = was.map(|was| format!("rename from {}\nrename to {}\n", quoted(was), quoted(path)));
    format!("diff --git {old} {new}\n{}", moved.unwrap_or_default())
}

fn before_last(bytes: &[u8]) -> usize {
    let (mut at, mut start, mut last) = (0, 0, &[][..]);
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        if line.starts_with(HEAD) && line != last {
            (start, last) = (at, line);
        }
        at += line.len();
    }
    start
}

fn text(bytes: &[u8]) -> String {
    let rest = bytes.utf8_chunks().last().map_or(&[][..], |c| c.invalid());
    let begun = std::str::from_utf8(rest).is_err_and(|e| e.error_len().is_none());
    let end = bytes.len() - if begun { rest.len() } else { 0 };
    String::from_utf8_lossy(bytes.get(..end).unwrap_or_default()).into_owned()
}

fn alone(dir: &Path, against: &str, new: &New, path: &str) -> Result<String, Error> {
    let mut out = String::new();
    let mut add = |(bytes, whole): (Vec<u8>, bool)| {
        out.push_str(&text(&bytes));
        if !whole {
            out.extend(["\n", CUT, "\n"]);
        }
        LIMIT.saturating_sub(bytes.len())
    };
    let mut room = LIMIT;
    if let Some(entry) = entries(dir, against)?.into_iter().find(|e| e.path == path) {
        let names = entry.was.iter().chain([&entry.path]);
        let names: Vec<String> = names.map(|n| format!(":(top,literal){n}")).collect();
        let args: Vec<&str> = [against, "--"]
            .into_iter()
            .chain(names.iter().map(String::as_str))
            .collect();
        room = add(read(dir, &args, Stdio::null(), LIMIT)?);
    }
    if let Some(name) = new.names.iter().find(|n| n.trim_end_matches('/') == path) {
        add(new.read(name, room)?);
    }
    Ok(out)
}

/// What a commit that goes past `leave` takes. Files that do not fit only have a name; `path` gives one of them.
pub fn diff(dir: &Path, scope: DiffScope, leave: &[String], path: Option<&str>) -> Result<String, Error> {
    if !is_repo(dir) {
        return fail("This folder is not a git repository");
    }
    let against = match scope {
        DiffScope::Working => head(dir),
        DiffScope::Branch => ground(dir, &branch(dir).unwrap_or_default())
            .0
            .and_then(|b| line(dir, &["merge-base", &b, "HEAD"]))
            .unwrap_or_else(|| head(dir)),
    };
    let new = New::of(dir, leave)?;
    if let Some(path) = path {
        return alone(dir, &against, &new, path);
    }
    let (bytes, whole) = read(dir, &[&against], Stdio::null(), LIMIT)?;
    let end = if whole { bytes.len() } else { before_last(&bytes) };
    let mut out = text(bytes.get(..end).unwrap_or_default());
    let mut left = String::new();
    if !whole {
        let shown: BTreeSet<String> = parse(&out).into_iter().map(|f| f.path).collect();
        for entry in entries(dir, &against)?.iter().filter(|e| !shown.contains(&e.path)) {
            left.extend([&heading(entry.was.as_deref(), &entry.path), LEFT, "\n"]);
        }
    }
    for (at, name) in new.names.iter().enumerate() {
        let room = LIMIT.saturating_sub(out.len());
        let read = (at < FILES && room > 0).then(|| new.read(name, room));
        match read {
            Some(Ok((bytes, true))) if !bytes.is_empty() => out.push_str(&text(&bytes)),
            _ => left.extend([&heading(None, name.trim_end_matches('/')), LEFT, "\n"]),
        }
    }
    Ok(out + &left)
}

#[cfg(test)]
mod tests {
    use shed_ui_core::diff::File;

    use super::*;
    use crate::git::commit;
    use crate::git::tests::repo;

    fn seen(at: &Path, path: Option<&str>) -> (String, Vec<File>) {
        let text = diff(at, DiffScope::Working, &[], path).unwrap();
        let files = parse(&text);
        (text, files)
    }

    fn split(files: &[File]) -> [Vec<&str>; 2] {
        [false, true].map(|left| {
            files
                .iter()
                .filter(|f| f.left == left)
                .map(|f| f.path.as_str())
                .collect()
        })
    }

    #[test]
    fn new_files_above_the_limit_are_named_and_can_be_loaded() {
        let dir = repo();
        let at = dir.path();
        commit(at, "first", &[]).unwrap();
        for n in 0..FILES {
            std::fs::write(at.join(format!("n{n:03}")), "x\n").unwrap();
        }
        let odd = ["z \"hi\" b/\u{e9}", "z b/last"];
        for name in odd {
            std::fs::create_dir_all(at.join(name).parent().unwrap()).unwrap();
            std::fs::write(at.join(name), "late\n").unwrap();
        }
        let (_, files) = seen(at, None);
        let [shown, left] = split(&files);
        assert_eq!((shown.len(), left), (FILES, odd.to_vec()));
        for name in odd {
            let (_, files) = seen(at, Some(name));
            assert_eq!(split(&files), [vec![name], vec![]]);
            assert_eq!(files[0].additions, 1);
        }
        assert_eq!(seen(at, Some("/etc/hosts")).0, "");
    }

    #[test]
    fn a_patch_above_the_limit_ends_after_a_whole_file() {
        let dir = repo();
        let at = dir.path();
        let names = ["a", "b", "c", "d"];
        for name in names {
            std::fs::write(at.join(name), "one\n").unwrap();
        }
        commit(at, "first", &[]).unwrap();
        std::fs::remove_file(at.join("a")).unwrap();
        std::os::unix::fs::symlink("c", at.join("a")).unwrap();
        std::fs::write(at.join("b"), "two\n".repeat(LIMIT / 4)).unwrap();
        std::fs::write(at.join("c"), "two\n").unwrap();
        std::fs::rename(at.join("d"), at.join("e")).unwrap();
        let (text, files) = seen(at, None);
        assert!(text.len() < LIMIT);
        assert_eq!(split(&files), [vec!["a", "e"], vec!["b", "c", "d"]]);
        assert_eq!(
            (files[1].additions, files.iter().any(|f| f.path == "a.txt")),
            (1, false)
        );
        assert_eq!(seen(at, Some("c")).1[0].additions, 1);
        let (text, files) = seen(at, Some("b"));
        assert!(text.len() < LIMIT + 99 && files[0].additions > 1000);
        assert_eq!(files[0].note.as_deref(), Some("Only the start is shown"));
    }

    #[test]
    fn a_letter_is_never_cut() {
        let dir = repo();
        let at = dir.path();
        commit(at, "first", &[]).unwrap();
        for (name, start) in [("one", ""), ("two", "x")] {
            std::fs::write(at.join(name), format!("{start}{}", "\u{e9}".repeat(LIMIT))).unwrap();
            let (text, files) = seen(at, Some(name));
            assert!(!text.contains(char::REPLACEMENT_CHARACTER));
            assert_eq!(
                (files.len(), files[0].note.as_deref()),
                (1, Some("Only the start is shown"))
            );
        }
    }

    #[test]
    fn a_file_in_the_middle_of_a_merge_does_not_hide_that_others_are_left_out() {
        let dir = repo();
        let at = dir.path();
        let put = |name: &str, text: &str| std::fs::write(at.join(name), text).unwrap();
        put("z", "one\n");
        commit(at, "first", &[]).unwrap();
        git(at, &["checkout", "-q", "-b", "side"]).unwrap();
        put("a.txt", "side\n");
        commit(at, "side", &[]).unwrap();
        git(at, &["checkout", "-q", "main"]).unwrap();
        put("a.txt", "main\n");
        commit(at, "main", &[]).unwrap();
        assert!(git(at, &["merge", "side"]).is_err());
        std::fs::remove_file(at.join("a.txt")).unwrap();
        put("b", "small\n");
        put("y", &"two\n".repeat(LIMIT / 4));
        git(at, &["add", "-N", "b", "y"]).unwrap();
        put("z", "two\n");
        let [shown, left] = split(&seen(at, None).1).map(|names| names.join(" "));
        assert!(shown.contains('b') && !shown.contains('y'), "{shown} | {left}");
        assert!(left.ends_with("y z") && !left.contains('b'), "{shown} | {left}");
    }

    fn put(at: &Path, name: &str, text: &str) {
        std::fs::create_dir_all(at.join(name).parent().unwrap()).unwrap();
        std::fs::write(at.join(name), text).unwrap();
    }

    fn only(files: &[File]) -> (&str, Option<&str>, u32, u32) {
        assert_eq!(files.len(), 1, "{files:?}");
        let f = &files[0];
        (&f.path, f.note.as_deref(), f.additions, f.deletions)
    }

    #[test]
    fn a_renamed_file_that_is_left_out_keeps_both_names() {
        let dir = repo();
        let at = dir.path();
        for name in ["a", "old", "p", "z"] {
            put(at, name, &format!("one\ntwo\n{name}\n"));
        }
        commit(at, "first", &[]).unwrap();
        put(at, "p", &"two\n".repeat(LIMIT / 4));
        put(at, "z", "one\ntwo\nfour\n");
        std::fs::create_dir(at.join("new b")).unwrap();
        git(at, &["mv", "old", "new b/z"]).unwrap();
        git(at, &["mv", "a", "q"]).unwrap();
        let (_, files) = seen(at, None);
        assert_eq!(split(&files), [vec!["new b/z"], vec!["p", "q", "z"]]);
        assert_eq!(files[2].note.as_deref(), Some("Renamed from a, not shown"));
        assert_eq!(only(&seen(at, Some("q")).1), ("q", Some("Renamed from a"), 0, 0));
        assert_eq!(only(&seen(at, Some("z")).1), ("z", None, 1, 1));
    }

    #[test]
    fn a_folder_of_the_repository_names_files_as_the_repository_does() {
        let dir = repo();
        let at = dir.path();
        put(at, "a", "one\n");
        put(at, "sub/z", "one\n");
        commit(at, "first", &[]).unwrap();
        put(at, "a", &"two\n".repeat(LIMIT / 4));
        put(at, "sub/z", "two\n");
        put(at, "sub/sub/z", "new\n");
        let sub = at.join("sub");
        for relative in ["false", "true"] {
            git(at, &["config", "diff.relative", relative]).unwrap();
            let (_, files) = seen(&sub, None);
            assert_eq!(split(&files), [vec!["sub/sub/z"], vec!["a", "sub/z"]]);
            assert_eq!(only(&seen(&sub, Some("sub/z")).1), ("sub/z", None, 1, 1));
        }
        assert_eq!(
            only(&seen(&sub, Some("sub/sub/z")).1),
            ("sub/sub/z", Some("New file"), 1, 0)
        );
    }

    #[test]
    fn a_file_that_became_a_link_or_left_the_index_is_loaded_whole() {
        let dir = repo();
        let at = dir.path();
        for name in ["a", "q", "r"] {
            put(at, name, "one\n");
        }
        commit(at, "first", &[]).unwrap();
        put(at, "a", &"two\n".repeat(LIMIT / 4));
        std::fs::remove_file(at.join("q")).unwrap();
        std::os::unix::fs::symlink("new", at.join("q")).unwrap();
        git(at, &["rm", "-q", "--cached", "r"]).unwrap();
        put(at, "r", "one\ntwo\n");
        assert_eq!(split(&seen(at, None).1), [vec![], vec!["r", "a", "q"]]);
        assert_eq!(only(&seen(at, Some("q")).1), ("q", Some("Replaced"), 1, 1));
        assert_eq!(only(&seen(at, Some("r")).1), ("r", Some("Replaced"), 2, 1));
    }

    #[test]
    fn a_repository_inside_is_named_unless_the_commit_goes_past_it() {
        let dir = repo();
        let at = dir.path();
        commit(at, "first", &[]).unwrap();
        let inside = at.join("one/two/nested");
        put(&inside, "x", "x\n");
        git(&inside, &["init", "-q"]).unwrap();
        git(&inside, &["add", "x"]).unwrap();
        let who = ["-c", "user.name=a", "-c", "user.email=a@example.com"];
        git(&inside, &[&who[..], &["commit", "-qm", "x"]].concat()).unwrap();
        assert_eq!(only(&seen(at, None).1), ("one/two/nested", Some("New file"), 1, 0));
        assert_eq!(seen(at, Some("one/two/nested")).0, seen(at, None).0);
        let leave = ["one/two/nested".to_owned()];
        assert_eq!(diff(at, DiffScope::Working, &leave, None).unwrap(), "");
        git(at, &["config", "advice.addEmbeddedRepo", "false"]).unwrap();
        commit(at, "both", &[]).unwrap();
        git(&inside, &[&who[..], &["commit", "-qm", "y", "--allow-empty"]].concat()).unwrap();
        git(at, &["config", "diff.ignoreSubmodules", "all"]).unwrap();
        assert_eq!(only(&seen(at, None).1), ("one/two/nested", None, 1, 1));
    }

    #[test]
    fn odd_names_of_new_files_are_read_as_they_are() {
        let dir = repo();
        let at = dir.path();
        commit(at, "first", &[]).unwrap();
        for n in 0..FILES {
            put(at, &format!("n{n:03}"), "x\n");
        }
        put(at, "-", "contents\n");
        put(at, "z\u{b}\u{85}name", "late\n");
        let (_, files) = seen(at, None);
        assert_eq!((files[0].path.as_str(), files[0].additions), ("-", 1));
        assert_eq!(split(&files)[1], ["n199", "z\u{b}\u{85}name"]);
        assert_eq!(
            only(&seen(at, Some("z\u{b}\u{85}name")).1),
            ("z\u{b}\u{85}name", Some("New file"), 1, 0)
        );
    }
}
