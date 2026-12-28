use std::fs::{File, Metadata};
use std::io::{BufRead as _, BufReader, Read as _};
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use crate::git::git;
use crate::{Error, fail};

const BUILT: [&str; 21] = [
    ".build",
    ".cache",
    ".gradle",
    ".mypy_cache",
    ".next",
    ".nuxt",
    ".parcel-cache",
    ".pytest_cache",
    ".ruff_cache",
    ".svelte-kit",
    ".tox",
    ".turbo",
    ".venv",
    "DerivedData",
    "Pods",
    "__pycache__",
    "build",
    "dist",
    "node_modules",
    "target",
    "venv",
];
const FINDER: &str = ".DS_Store";
const MANY: usize = 1_000;
const RULES: u64 = 4 << 10;
/// How much is read at most to compare the files of one worktree.
pub const ROOM: u64 = 64 << 20;

/// The ignored files of a folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ignored {
    /// Those that only it has, as far as they were compared.
    pub only: Vec<String>,
    /// All of them with their size and time, to see a change without reading them again.
    pub stamps: Vec<String>,
}

struct Search<'a> {
    at: &'a Path,
    whole: PathBuf,
    source: Option<PathBuf>,
    known: &'a [PathBuf],
    room: &'a mut u64,
    found: Ignored,
}

fn is_built(name: &std::ffi::OsStr) -> bool {
    BUILT.iter().any(|b| name == *b)
}

fn same(one: &Path, other: &Path) -> std::io::Result<bool> {
    let [mut one, mut other] = [BufReader::new(File::open(one)?), BufReader::new(File::open(other)?)];
    loop {
        let (left, right) = (one.fill_buf()?, other.fill_buf()?);
        let count = left.len().min(right.len());
        if count == 0 || left.get(..count) != right.get(..count) {
            return Ok(left.is_empty() && right.is_empty());
        }
        one.consume(count);
        other.consume(count);
    }
}

fn stamp(meta: &Metadata) -> String {
    let (written, changed) = ((meta.mtime(), meta.mtime_nsec()), (meta.ctime(), meta.ctime_nsec()));
    format!("{} {written:?} {changed:?}", meta.len())
}

impl<'a> Search<'a> {
    fn new(at: &'a Path, source: Option<&Path>, known: &'a [PathBuf], room: &'a mut u64) -> Result<Self, Error> {
        let whole = at.canonicalize()?;
        let source = source.and_then(|s| s.canonicalize().ok()).filter(|s| *s != whole);
        Ok(Self {
            at,
            whole,
            source,
            known,
            room,
            found: Ignored::default(),
        })
    }

    fn twin(&self, path: &Path) -> Option<(PathBuf, Metadata)> {
        let source = self.source.as_ref()?;
        let twin = source.join(path).canonicalize().ok()?;
        let apart = twin.starts_with(source) && !twin.starts_with(&self.whole);
        let meta = twin.metadata().ok().filter(|m| apart && m.is_file())?;
        Some((twin, meta))
    }

    fn file(&mut self, path: &Path) {
        if path.file_name().is_some_and(|n| n == FINDER) {
            return;
        }
        let name = path.display().to_string();
        let meta = match self.at.join(path).symlink_metadata() {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return,
            Err(_) => return self.keep(name),
        };
        let twin = self.twin(path);
        let other = twin.as_ref().map_or_default(|(_, m)| stamp(m));
        self.found.stamps.push(format!("{name} {} {other}", stamp(&meta)));
        let size = meta.len();
        let copied = twin.is_some_and(|(twin, m)| {
            let fits = m.len() == size && size <= *self.room;
            *self.room -= if fits { size } else { 0 };
            fits && same(&self.at.join(path), &twin).unwrap_or(false)
        });
        if !copied {
            self.found.only.push(name);
        }
    }

    fn keep(&mut self, name: String) {
        self.found.stamps.push(name.clone());
        self.found.only.push(name);
    }

    fn inside(&self, folder: &Path) -> std::io::Result<Vec<PathBuf>> {
        let (mut files, mut folders, mut seen) = (Vec::new(), vec![folder.to_owned()], 0);
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(self.at.join(&folder))? {
                let entry = entry?;
                let path = folder.join(entry.file_name());
                seen += 1;
                if seen > MANY {
                    return Err(std::io::Error::other("too many files"));
                }
                if !entry.file_type()?.is_dir() {
                    files.push(path);
                } else if !is_built(&entry.file_name()) && !self.known.contains(&self.at.join(&path)) {
                    folders.push(path);
                }
            }
        }
        files.sort();
        Ok(files)
    }

    fn entry(&mut self, name: &str) {
        let path = Path::new(name.trim_end_matches('/'));
        if !name.ends_with('/') {
            self.file(path);
        } else if !path.file_name().is_some_and(is_built) && !self.known.contains(&self.at.join(path)) {
            match self.inside(path) {
                Ok(files) => files.iter().for_each(|f| self.file(f)),
                Err(_) => self.keep(name.to_owned()),
            }
        }
    }

    fn shuts(&self, name: &str) -> Option<PathBuf> {
        let path = Path::new(name);
        let folder = path.parent().filter(|f| f.file_name().is_some_and(is_built))?;
        if path.file_name()? != ".gitignore" {
            return None;
        }
        let mut rules = String::new();
        let file = File::open(self.at.join(path)).ok()?;
        file.metadata().ok().filter(|m| m.len() <= RULES)?;
        file.take(RULES).read_to_string(&mut rules).ok()?;
        let inside = git(self.at, &["ls-files", "-z", "--", &folder.display().to_string()]).ok()?;
        (rules.lines().any(|l| l.trim() == "*") && inside.is_empty()).then(|| folder.to_owned())
    }

    fn run(mut self) -> Result<Ignored, Error> {
        let args = [
            "status",
            "--porcelain",
            "-z",
            "--no-renames",
            "--untracked-files=all",
            "--ignored=matching",
        ];
        let out = git(self.at, &args)?;
        let all: Vec<&str> = out.split('\0').filter_map(|l| l.strip_prefix("!! ")).collect();
        let shut: Vec<PathBuf> = all.iter().filter_map(|name| self.shuts(name)).collect();
        for name in all {
            if !shut.iter().any(|folder| Path::new(name).starts_with(folder)) {
                self.entry(name);
            }
        }
        Ok(self.found)
    }
}

/// The ignored files of a folder without build output and what is in `known`. Those that are the same in `source` are only copies, and `room` is how much may still be read to see that.
pub fn look(dir: &Path, source: Option<&Path>, known: &[PathBuf], room: &mut u64) -> Result<Ignored, Error> {
    let whole = dir.canonicalize()?;
    let mut found = Search::new(dir, source, known, room)?.run()?;
    if dir.join(".gitmodules").exists() {
        for module in git(dir, &["submodule", "--quiet", "foreach", "--recursive", "pwd -P"])?.lines() {
            let Ok(name) = Path::new(module).strip_prefix(&whole) else {
                return fail(format!("{module} is not where its submodule belongs"));
            };
            let twin = source.map(|s| s.join(name));
            let more = Search::new(Path::new(module), twin.as_deref(), known, room)?.run()?;
            found.take(name, more);
        }
    }
    Ok(found)
}

impl Ignored {
    /// Add what a folder at `name` has.
    pub fn take(&mut self, name: &Path, more: Self) {
        let named = |all: Vec<String>| {
            let all = all.into_iter();
            all.map(|f| name.join(f).display().to_string()).collect::<Vec<_>>()
        };
        self.only.extend(named(more.only));
        self.stamps.extend(named(more.stamps));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::add_worktree;

    fn only_here(dir: &Path, source: Option<&Path>, known: &[PathBuf]) -> Result<Vec<String>, Error> {
        let mut room = ROOM;
        Ok(look(dir, source, known, &mut room)?.only)
    }

    fn write(at: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let path = at.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }

    fn repo(at: &Path, ignore: &str) {
        write(at, &[(".gitignore", ignore)]);
        git(at, &["init", "-q", "-b", "main"]).unwrap();
        git(at, &["config", "core.excludesFile", "/dev/null"]).unwrap();
        save(at);
    }

    fn save(at: &Path) {
        git(at, &["add", "."]).unwrap();
        let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        git(at, &[&who[..], &["commit", "-qm", "more"]].concat()).unwrap();
    }

    fn both(ignore: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (from, at) = (dir.path().join("shop"), dir.path().join("shop/trees/x"));
        repo(&from, ignore);
        add_worktree(&from, &at, "x", None, true).unwrap();
        (dir, from, at)
    }

    #[test]
    fn only_what_differs_from_the_project_counts() {
        let (_dir, from, at) = both(".env*\nlocal/\n.DS_Store\n");
        let same = [(".env", "a"), ("local/in/key", "k"), ("local/other", "old")];
        write(&from, &same);
        write(&at, &same);
        write(
            &at,
            &[("local/other", "new"), (".env.mine", ""), ("web/.DS_Store", "x")],
        );
        std::os::unix::fs::symlink(from.join(".env"), at.join(".env.link")).unwrap();
        let found = |source| only_here(&at, source, &[]).unwrap();
        assert_eq!(found(Some(&from)), [".env.mine", "local/other"]);
        let all = [".env", ".env.mine", "local/in/key", "local/other"];
        assert_eq!(found(None), all);
        assert_eq!(found(Some(&at)), all);
        std::fs::remove_dir_all(from.join("local")).unwrap();
        std::os::unix::fs::symlink(at.join("local"), from.join("local")).unwrap();
        assert_eq!(found(Some(&from)), [".env.mine", "local/in/key", "local/other"]);
    }

    #[test]
    fn build_output_does_not_count_but_a_file_beside_tracked_ones_does() {
        let (_dir, from, at) = both("target/\nnode_modules\n__pycache__/\n.env\nlocal/\n");
        write(&at, &[("build/run.sh", "x")]);
        save(&at);
        let output = [
            "target/a",
            "web/node_modules/a/b",
            "app/__pycache__/a.pyc",
            ".venv/a",
            "local/dist/a",
        ];
        write(&at, &output.map(|name| (name, "x")));
        write(&at, &[(".venv/.gitignore", "*\n")]);
        assert_eq!(only_here(&at, Some(&from), &[]).unwrap(), [""; 0]);
        write(&at, &[("build/.env", "x"), ("dist/.env", "x"), ("target.d/.env", "x")]);
        assert_eq!(
            only_here(&at, Some(&from), &[]).unwrap(),
            ["build/.env", "dist/.env", "target.d/.env"]
        );
    }

    #[test]
    fn a_big_folder_counts_as_a_whole_without_a_look_inside() {
        let (_dir, from, at) = both("data/\n");
        for n in 0..=MANY {
            write(&at, &[(&format!("data/{n}"), "x")]);
        }
        assert_eq!(only_here(&at, Some(&from), &[]).unwrap(), ["data/"]);
        std::fs::remove_file(at.join("data/0")).unwrap();
        assert_eq!(only_here(&at, Some(&from), &[]).unwrap().len(), MANY);
    }

    #[test]
    fn a_checkout_inside_is_left_out_only_when_it_is_known() {
        let (_dir, from, at) = both("apps/\n");
        repo(&at.join("apps/web"), "");
        write(&at, &[("apps/notes", "x")]);
        assert_eq!(
            only_here(&at, Some(&from), &[at.join("apps/web")]).unwrap(),
            ["apps/notes"]
        );
        assert!(only_here(&at, Some(&from), &[]).unwrap().len() > 1);
    }

    #[test]
    fn ignored_files_in_a_submodule_count_too() {
        let (dir, from, at) = both(".env\n");
        let lib = dir.path().join("lib");
        repo(&lib, ".env\n");
        let local = ["-c", "protocol.file.allow=always", "submodule", "add", "-q"];
        for place in [&from, &at] {
            git(place, &[&local[..], &[&lib.display().to_string(), "lib"]].concat()).unwrap();
            write(place, &[("lib/.env", "a")]);
        }
        assert_eq!(only_here(&at, Some(&from), &[]).unwrap(), [""; 0]);
        write(&at, &[("lib/.env", "b")]);
        assert_eq!(only_here(&at, Some(&from), &[]).unwrap(), ["lib/.env"]);
    }

    #[test]
    fn all_folders_share_one_allowance_and_a_change_shows_without_reading() {
        let (_dir, from, at) = both(".env*\n");
        let big = "x".repeat(100_000);
        for place in [&from, &at] {
            write(place, &[(".env.a", &big), (".env.b", &big)]);
        }
        let mut room = 150_000;
        let once = look(&at, Some(&from), &[], &mut room).unwrap();
        assert_eq!((once.only.as_slice(), room), (&[".env.b".to_owned()][..], 50_000));
        let blind = || look(&at, Some(&from), &[], &mut 0).unwrap();
        assert_eq!((blind().only.len(), blind().stamps), (2, once.stamps.clone()));
        write(&at, &[(".env.a", &big.replacen('x', "y", 1))]);
        assert_ne!(blind().stamps, once.stamps);
        assert_eq!(only_here(&at, Some(&from), &[]).unwrap(), [".env.a"]);
        write(&at, &[(".env.a", &format!("{}y", &big[1..]))]);
        assert_eq!(only_here(&at, Some(&from), &[]).unwrap(), [".env.a"]);
    }

    #[test]
    fn a_change_shows_although_its_size_and_time_were_put_back() {
        let (_dir, from, at) = both(".env\n");
        for place in [&from, &at] {
            write(place, &[(".env", "one")]);
        }
        let blind = || look(&at, Some(&from), &[], &mut 0).unwrap().stamps;
        let (before, file) = (blind(), at.join(".env"));
        let was = file.metadata().unwrap().modified().unwrap();
        std::fs::write(&file, "two").unwrap();
        File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(was)
            .unwrap();
        assert_eq!(file.metadata().unwrap().modified().unwrap(), was);
        assert_ne!(blind(), before);
    }

    #[test]
    fn a_build_folder_is_judged_by_a_small_file_of_rules_alone() {
        let (_dir, from, at) = both("");
        write(&at, &[(".venv/.gitignore", "*\n"), (".venv/made", "x")]);
        assert_eq!(only_here(&at, Some(&from), &[]).unwrap(), [""; 0]);
        for long in [
            format!("{}*\n", "#\n".repeat(5_000)),
            format!("*\n{}!made\n", "#\n".repeat(5_000)),
        ] {
            write(&at, &[(".venv/.gitignore", &long)]);
            let found = only_here(&at, Some(&from), &[]).unwrap();
            assert!(found.contains(&".venv/.gitignore".to_owned()), "{found:?}");
        }
    }
}
