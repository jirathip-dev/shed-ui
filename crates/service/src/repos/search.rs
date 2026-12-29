use std::collections::{BTreeMap, VecDeque};
use std::fs::DirEntry;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use shed_ui_core::{Dir, Entry, Found, Inside, Project};

use super::disk;
use super::find::{Kind, kind_of};
use crate::{Error, fail};

const DEEP: usize = 5;
const COUNTED: usize = 1_000;
const COUNTING: Duration = Duration::from_secs(1);
const TILDE: &str = "~";
const LEFT_OUT: [&str; 3] = ["node_modules", "target", "vendor"];
const TIMES: [&str; 3] = ["HEAD", "index", "logs/HEAD"];
const ASKED: [&str; 7] = [
    "Documents",
    "Desktop",
    "Downloads",
    "Pictures",
    "Movies",
    "Music",
    "Library",
];
const CLOUDS: [&str; 5] = ["iCloud Drive", "Dropbox", "Google Drive", "OneDrive", "Box"];
const BUNDLES: [&str; 18] = [
    "app",
    "appex",
    "bundle",
    "framework",
    "plugin",
    "kext",
    "xpc",
    "xcframework",
    "xcodeproj",
    "xcworkspace",
    "xcarchive",
    "playground",
    "photoslibrary",
    "musiclibrary",
    "tvlibrary",
    "imovielibrary",
    "fcpbundle",
    "sparsebundle",
];
const OUTSIDE: &str = "Only folders in the home folder of that computer can be opened here";
const HIDDEN: &str = "Hidden folders cannot be opened here";
const GONE: &str = "That folder is not there";
const FILE: &str = "That is not a folder";
const CLOSED: &str = "That folder cannot be read";
const REFUSED: &str = "macOS did not allow shed-ui to open this folder. Allow it on that computer in System Settings, \
                       under Privacy & Security, Files and Folders";

fn is_guarded(name: &str, mac: bool) -> bool {
    let cloud = |one: &&str| {
        let same = name.get(..one.len()).is_some_and(|s| s.eq_ignore_ascii_case(one));
        same && name
            .get(one.len()..)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    mac && (ASKED.iter().any(|one| name.eq_ignore_ascii_case(one)) || CLOUDS.iter().any(cloud))
}

fn is_bundle(name: &str, mac: bool) -> bool {
    let kind = Path::new(name).extension().and_then(|e| e.to_str());
    mac && kind.is_some_and(|kind| BUNDLES.iter().any(|b| kind.eq_ignore_ascii_case(b)))
}

/// When a search for projects ends although there may be more.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    pub number: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_secs(3),
            number: 500,
        }
    }
}

/// Looks for folders in the person's home folder, and nowhere else.
#[derive(Debug)]
pub struct Search {
    home: PathBuf,
    named: PathBuf,
    mac: bool,
    added: BTreeMap<String, String>,
}

fn project(at: &Path) -> Option<Kind> {
    let dot = at.join(".git");
    let kind = disk::about(&dot).ok()?.file_type();
    let whole = kind.is_file() || (kind.is_dir() && disk::about(&dot.join("HEAD")).is_ok());
    whole.then(|| kind_of(at)).flatten()
}

fn used(at: &Path) -> Option<u64> {
    let time = |name: &str| {
        let changed = disk::about(&at.join(".git").join(name)).ok()?.modified().ok()?;
        Some(changed.duration_since(UNIX_EPOCH).ok()?.as_secs())
    };
    TIMES.iter().filter_map(|name| time(name)).max()
}

fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

impl Search {
    /// `mac`: with the rules of macOS, which asks at the computer before a program may open some folders.
    pub fn new(home: &Path, mac: bool, projects: &[Project]) -> Result<Self, Error> {
        let named = home.to_owned();
        let Some(home) = home.canonicalize().ok().filter(|h| h.parent().is_some()) else {
            return fail("The home folder of that computer cannot be found");
        };
        let listed = projects.iter().filter(|p| !p.archived);
        let added = listed.map(|p| (p.path.clone(), p.id.clone())).collect();
        Ok(Self {
            home,
            named,
            mac,
            added,
        })
    }

    fn rest<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        path.strip_prefix(&self.home)
            .or_else(|_| path.strip_prefix(&self.named))
            .ok()
    }

    fn check(&self, path: &Path) -> Result<PathBuf, Error> {
        let Some(rest) = self.rest(path) else {
            return fail(OUTSIDE);
        };
        for part in rest.components() {
            let Component::Normal(name) = part else {
                return fail(OUTSIDE);
            };
            let name = name.to_string_lossy();
            if name.starts_with('.') {
                return fail(HIDDEN);
            }
            if is_bundle(&name, self.mac) {
                return fail(FILE);
            }
        }
        let inside = rest.components().next().is_some();
        Ok(if inside {
            self.home.join(rest)
        } else {
            self.home.clone()
        })
    }

    fn guards(&self, path: &Path) -> bool {
        let first = self.rest(path).and_then(|rest| rest.components().next());
        first.is_some_and(|name| is_guarded(&name.as_os_str().to_string_lossy(), self.mac))
    }

    fn refusal(&self, path: &Path, why: ErrorKind) -> Error {
        let said = match why {
            ErrorKind::PermissionDenied if self.guards(path) => REFUSED,
            ErrorKind::PermissionDenied => CLOSED,
            ErrorKind::NotADirectory => FILE,
            _ => GONE,
        };
        Error(said.to_owned())
    }

    fn open(&self, path: &str) -> Result<PathBuf, Error> {
        let given = match path.trim_end_matches('/').strip_prefix(TILDE) {
            Some("") => self.home.clone(),
            Some(rest) if rest.starts_with('/') => self.home.join(rest.trim_start_matches('/')),
            _ => PathBuf::from(path),
        };
        let given = self.check(&given)?;
        let real = disk::real(&given).map_err(|e| self.refusal(&given, e.kind()))?;
        let real = self.check(&real)?;
        if disk::is_folder(&real) { Ok(real) } else { fail(FILE) }
    }

    fn shown(&self, path: &Path) -> String {
        let rest = self.rest(path).unwrap_or(path);
        if rest.as_os_str().is_empty() {
            TILDE.to_owned()
        } else {
            format!("{TILDE}/{}", rest.display())
        }
    }

    fn may_show(&self, name: &str) -> bool {
        !name.starts_with('.') && !is_bundle(name, self.mac)
    }

    fn folder(&self, entry: &DirEntry) -> Option<String> {
        let name = entry.file_name().into_string().ok().filter(|n| self.may_show(n))?;
        entry.file_type().is_ok_and(|t| t.is_dir()).then_some(name)
    }

    fn linked(&self, from: &Path, entry: &DirEntry) -> Option<(String, PathBuf)> {
        let name = entry.file_name().into_string().ok().filter(|n| self.may_show(n))?;
        entry.file_type().ok().filter(std::fs::FileType::is_symlink)?;
        let to = plain(&from.join(disk::target(&entry.path()).ok()?));
        let to = self.check(&to).ok()?;
        let asked = |at: &Path| self.guards(at) && !self.guards(from);
        if asked(&to) {
            return None;
        }
        let real = self.check(&disk::real(&to).ok()?).ok()?;
        (real != self.home && !asked(&real) && disk::is_folder(&real)).then_some((name, real))
    }

    fn count(&self, at: &Path) -> Option<u32> {
        let mut count = 0;
        for (n, entry) in disk::list(at).ok()?.enumerate() {
            if n == COUNTED {
                return None;
            }
            count += u32::from(self.folder(&entry.ok()?).is_some());
        }
        Some(count)
    }

    fn dir(&self, name: String, at: &Path) -> Dir {
        let path = at.display().to_string();
        Dir {
            name,
            shown: self.shown(at),
            added: self.added.get(&path).cloned(),
            path,
            ..Dir::default()
        }
    }

    /// The folders right inside one; the home folder when none is named.
    pub fn look(&self, path: Option<&str>) -> Result<Inside, Error> {
        let at = self.open(path.unwrap_or(TILDE))?;
        let entries = disk::list(&at).map_err(|e| self.refusal(&at, e.kind()))?;
        let begun = Instant::now();
        let mut folders = Vec::new();
        for entry in entries.flatten() {
            let own = self.folder(&entry).map(|name| (name, entry.path()));
            let Some((name, real)) = own.or_else(|| self.linked(&at, &entry)) else {
                continue;
            };
            let mut dir = self.dir(name, &real);
            if at != self.home || !self.guards(&real) {
                dir.git = project(&real) == Some(Kind::Inside);
                dir.used = used(&real).filter(|_| dir.git);
                dir.folders = (begun.elapsed() < COUNTING).then(|| self.count(&real)).flatten();
            }
            folders.push(dir);
        }
        folders.sort_by_cached_key(|d| (d.name.to_lowercase(), d.name.clone()));
        let above = at.ancestors().skip(1).take_while(|a| a.starts_with(&self.home));
        let mut above: Vec<Entry> = above
            .map(|a| Entry {
                name: if a == self.home {
                    TILDE.to_owned()
                } else {
                    a.file_name().unwrap_or_default().to_string_lossy().into_owned()
                },
                path: a.display().to_string(),
                folder: true,
            })
            .collect();
        above.reverse();
        Ok(Inside {
            path: at.display().to_string(),
            shown: self.shown(&at),
            above,
            folders,
        })
    }

    /// The Git projects, the latest used first. The nearest ones are found first, for when there are too many.
    pub fn find(&self, limits: Limits) -> Found {
        let begun = Instant::now();
        let mut out = Found {
            projects: Vec::new(),
            all: true,
        };
        let mut next = VecDeque::from([(self.home.clone(), 1)]);
        'all: while let Some((at, level)) = next.pop_front() {
            for entry in disk::list(&at).into_iter().flatten().flatten() {
                if begun.elapsed() >= limits.time || out.projects.len() >= limits.number {
                    out.all = false;
                    break 'all;
                }
                let Some(name) = self.folder(&entry) else { continue };
                let real = entry.path();
                if LEFT_OUT.contains(&name.as_str()) || self.guards(&real) {
                    continue;
                }
                match project(&real) {
                    Some(Kind::Inside) => out.projects.push(Dir {
                        git: true,
                        used: used(&real),
                        ..self.dir(name, &real)
                    }),
                    None if level < DEEP && !disk::is_file(&real.join(".git")) => next.push_back((real, level + 1)),
                    _ => {}
                }
            }
        }
        out.projects
            .sort_by(|a, b| b.used.cmp(&a.used).then_with(|| a.path.cmp(&b.path)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(home: &Path, projects: &[&str], folders: &[&str]) {
        for name in projects {
            std::fs::create_dir_all(home.join(name).join(".git")).unwrap();
            std::fs::write(home.join(name).join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        }
        for name in folders {
            std::fs::create_dir_all(home.join(name)).unwrap();
        }
    }

    fn names(all: &[Dir]) -> Vec<&str> {
        all.iter().map(|d| d.shown.trim_start_matches("~/")).collect()
    }

    fn found(home: &Path, mac: bool, limits: Limits) -> (Vec<String>, bool) {
        let found = Search::new(home, mac, &[]).unwrap().find(limits);
        let mut all: Vec<String> = names(&found.projects).into_iter().map(str::to_owned).collect();
        all.sort();
        (all, found.all)
    }

    #[test]
    fn a_search_ends_at_its_number_and_its_time_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        made(dir.path(), &["a", "b", "c", "in/d"], &[]);
        let limits = |number, secs| Limits {
            number,
            time: Duration::from_secs(secs),
        };
        assert_eq!(found(dir.path(), false, limits(9, 60)).0, ["a", "b", "c", "in/d"]);
        assert!(found(dir.path(), false, limits(9, 60)).1);
        let (some, all) = found(dir.path(), false, limits(3, 60));
        assert_eq!((some, all), (vec!["a".into(), "b".into(), "c".into()], false));
        assert_eq!(found(dir.path(), false, limits(9, 0)), (Vec::new(), false));
    }

    #[test]
    fn on_macos_nothing_is_opened_that_the_person_is_asked_for_there() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let guarded = ["Documents/a", "library/b", "Dropbox (Work)/c", "OneDrive - Example/d"];
        made(home, &guarded, &[]);
        made(home, &["code/e", "Boxes/f", "code/Documents/g"], &[]);
        std::os::unix::fs::symlink(home.join("Documents/a"), home.join("code/away")).unwrap();
        std::os::unix::fs::symlink(home.join("Documents/a"), home.join("Documents/again")).unwrap();
        std::os::unix::fs::symlink(home.join("Documents"), home.join("hop")).unwrap();
        std::os::unix::fs::symlink(home.join("hop/a"), home.join("code/further")).unwrap();
        let (all, _) = found(home, false, Limits::default());
        assert_eq!(all.len(), 7);
        let (all, _) = found(home, true, Limits::default());
        assert_eq!(all, ["Boxes/f", "code/Documents/g", "code/e"]);
        let search = Search::new(home, true, &[]).unwrap();
        let counted = |path: Option<&str>| -> Vec<(String, Option<u32>)> {
            let all = search.look(path).unwrap().folders;
            all.into_iter().map(|d| (d.name, d.folders)).collect()
        };
        let own = [
            ("Boxes", Some(1)),
            ("code", Some(2)),
            ("Documents", None),
            ("Dropbox (Work)", None),
            ("library", None),
            ("OneDrive - Example", None),
        ];
        assert_eq!(counted(None), own.map(|(name, n)| (name.to_owned(), n)));
        assert_eq!(
            names(&search.look(Some("~/code")).unwrap().folders),
            ["code/Documents", "code/e"]
        );
        let inside = search.look(Some("~/Documents")).unwrap().folders;
        assert_eq!(names(&inside), ["Documents/a", "Documents/a"]);
        assert!(inside.iter().all(|d| d.git && d.folders == Some(0)));
        let told = |path: &str| search.refusal(&home.join(path), ErrorKind::PermissionDenied).0;
        assert!(told("Documents/a").contains("Files and Folders"));
        assert_eq!(told("code"), CLOSED);
    }

    #[test]
    fn a_folder_that_macos_asks_for_is_not_touched_before_the_person_opens_it() {
        let dir = tempfile::tempdir().unwrap();
        let home = &dir.path().canonicalize().unwrap();
        made(home, &["Documents/a", "Dropbox/b", "Library/c", "code/d"], &[]);
        for (to, name) in [
            ("Documents/a", "code/away"),
            ("Documents", "hop"),
            ("hop/a", "code/further"),
        ] {
            std::os::unix::fs::symlink(home.join(to), home.join(name)).unwrap();
        }
        let search = Search::new(home, true, &[]).unwrap();
        let asks = || -> Vec<PathBuf> {
            let all = disk::touched();
            assert!(all.contains(&home.join("code")) || all.contains(&home.join("Documents")));
            all.into_iter().filter(|at| search.guards(at)).collect()
        };
        assert_eq!(names(&search.find(Limits::default()).projects), ["code/d"]);
        assert_eq!(asks(), Vec::<PathBuf>::new());
        assert_eq!(search.look(None).unwrap().folders.len(), 4);
        assert_eq!(asks(), Vec::<PathBuf>::new());
        assert_eq!(names(&search.look(Some("~/code")).unwrap().folders), ["code/d"]);
        assert_eq!(asks(), Vec::<PathBuf>::new());
        search.look(Some("~/Documents")).unwrap();
        assert!(asks().contains(&home.join("Documents/a")));
    }

    #[test]
    fn every_look_at_a_folder_is_written_down() {
        let dir = tempfile::tempdir().unwrap();
        let home = &dir.path().canonicalize().unwrap();
        made(home, &["whole"], &["plain", "part"]);
        std::fs::write(home.join("part/.git"), "gitdir: ../whole/.git/modules/part").unwrap();
        let looks = |name: &str| {
            disk::touched();
            let kind = project(&home.join(name));
            (kind, disk::touched().len())
        };
        assert_eq!(looks("whole"), (Some(Kind::Inside), 3));
        assert_eq!(looks("part"), (Some(Kind::Module), 3));
        assert_eq!(looks("plain"), (None, 1));
        Search::new(home, true, &[]).unwrap().find(Limits::default());
        let all = disk::touched();
        let of = |at: &str| all.iter().filter(|p| **p == home.join(at)).count();
        assert_eq!((of("plain"), of("plain/.git"), of("part/.git")), (1, 2, 3));
    }

    #[test]
    fn a_bundle_of_macos_is_no_folder() {
        let dir = tempfile::tempdir().unwrap();
        made(
            dir.path(),
            &["Notes.app/a"],
            &["Family.photoslibrary/originals", "code.d"],
        );
        let search = |mac| Search::new(dir.path(), mac, &[]).unwrap();
        assert_eq!(names(&search(true).look(None).unwrap().folders), ["code.d"]);
        assert_eq!(search(true).find(Limits::default()).projects, []);
        for path in ["~/Notes.app", "~/Notes.app/a", "~/Family.photoslibrary/originals"] {
            assert_eq!(search(true).look(Some(path)).unwrap_err().0, FILE);
        }
        assert_eq!(search(false).look(None).unwrap().folders.len(), 3);
    }

    #[test]
    fn a_folder_with_very_many_things_is_not_counted() {
        let dir = tempfile::tempdir().unwrap();
        made(dir.path(), &[], &["few/a", "many"]);
        for n in 0..=COUNTED {
            std::fs::write(dir.path().join("many").join(n.to_string()), "").unwrap();
        }
        let all = Search::new(dir.path(), false, &[]).unwrap().look(None).unwrap();
        let counted: Vec<_> = all.folders.iter().map(|d| d.folders).collect();
        assert_eq!(counted, [Some(1), None]);
    }

    #[test]
    fn the_root_of_the_disk_is_no_home_folder() {
        assert!(Search::new(Path::new("/"), false, &[]).is_err());
        assert!(Search::new(Path::new(""), false, &[]).is_err());
    }
}
