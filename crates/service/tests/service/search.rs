use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::Command as Shell;
use std::time::{Duration, UNIX_EPOCH};

use shed_ui_core::{Dir, Found, Inside, ProjectCall, Reply};

use crate::rig::{Rig, rig};

fn home(rig: &Rig) -> PathBuf {
    let home = rig.dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    home.canonicalize().unwrap()
}

fn git(at: &Path, args: &[&str]) {
    let own = [
        "-c",
        "user.name=a",
        "-c",
        "user.email=a@localhost",
        "-c",
        "protocol.file.allow=always",
    ];
    let done = Shell::new("git").args(own).args(args).current_dir(at).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

fn project(at: &Path) {
    std::fs::create_dir_all(at).unwrap();
    git(at, &["init", "-qb", "main"]);
    git(at, &["commit", "-qm", "start", "--allow-empty"]);
}

fn touched(at: &Path, name: &str, secs: u64) {
    let file = std::fs::File::options()
        .append(true)
        .open(at.join(".git").join(name))
        .unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
}

fn last_used(at: &Path, secs: u64) {
    if !at.join(".git/index").exists() {
        std::fs::write(at.join(".git/index"), "").unwrap();
    }
    for name in ["HEAD", "index", "logs/HEAD"] {
        touched(at, name, secs);
    }
}

fn find(rig: &Rig) -> Found {
    match rig.call(ProjectCall::Find) {
        Reply::Found { found } => found,
        other => panic!("{other:?}"),
    }
}

fn look(rig: &Rig, path: Option<&str>) -> Result<Inside, String> {
    let path = path.map(str::to_owned);
    match rig.session.call(ProjectCall::Look { path }) {
        Ok(Reply::Inside { inside }) => Ok(inside),
        Ok(other) => panic!("{other:?}"),
        Err(why) => Err(why.to_string()),
    }
}

fn shown(all: &[Dir]) -> Vec<&str> {
    all.iter().map(|d| d.shown.as_str()).collect()
}

#[test]
fn projects_are_found_by_their_last_use_in_any_of_three_files() {
    let rig = rig();
    let home = home(&rig);
    assert_eq!(
        find(&rig),
        Found {
            projects: Vec::new(),
            all: true
        }
    );
    for (name, file, secs) in [
        ("old", "HEAD", 100),
        ("code/index", "index", 400),
        ("code/deep/down/here", "logs/HEAD", 300),
        ("head", "HEAD", 200),
    ] {
        project(&home.join(name));
        last_used(&home.join(name), 50);
        touched(&home.join(name), file, secs);
    }
    project(&home.join("a/b/c/d/e/too-deep"));
    let found = find(&rig);
    assert_eq!(
        shown(&found.projects),
        ["~/code/index", "~/code/deep/down/here", "~/head", "~/old"]
    );
    let first = &found.projects[0];
    assert_eq!((first.name.as_str(), first.used, first.git), ("index", Some(400), true));
    assert_eq!(first.path, home.join("code/index").display().to_string());
    assert!(found.all && found.projects.iter().all(|d| d.added.is_none() && d.folders.is_none()));
}

#[test]
fn what_belongs_to_another_project_or_is_hidden_is_not_found() {
    let rig = rig();
    let home = home(&rig);
    let main = home.join("main");
    let away = rig.dir.path().join("away");
    for at in [&main, &away] {
        project(at);
    }
    for name in [
        ".hidden",
        "code/.cache/x",
        "web/node_modules/x",
        "rust/target/x",
        "go/vendor/x",
        "main/inner",
    ] {
        project(&home.join(name));
    }
    git(&main, &["worktree", "add", "-q", "../tree"]);
    project(&home.join("tree/inner"));
    project(&home.join("parts"));
    git(&home.join("parts"), &["submodule", "add", "-q", "../main", "sub"]);
    std::fs::rename(home.join("parts/sub"), home.join("sub")).unwrap();
    symlink(&away, home.join("away")).unwrap();
    symlink(&main, home.join("again")).unwrap();
    std::fs::create_dir_all(home.join("empty/.git")).unwrap();
    let found = find(&rig);
    let mut all = shown(&found.projects);
    all.sort_unstable();
    assert_eq!((all, found.all), (vec!["~/main", "~/parts"], true));
}

#[test]
fn a_folder_that_cannot_be_read_stops_no_search_and_says_so_when_it_is_opened() {
    let rig = rig();
    let home = home(&rig);
    project(&home.join("closed/in"));
    project(&home.join("open"));
    let closed = home.join("closed");
    let rights = |mode| std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(mode)).unwrap();
    rights(0o000);
    let found = find(&rig);
    let inside = look(&rig, None);
    let refused = look(&rig, Some("~/closed"));
    rights(0o755);
    assert_eq!((shown(&found.projects), found.all), (vec!["~/open"], true));
    let folders = inside.unwrap().folders;
    assert_eq!(shown(&folders), ["~/closed", "~/open"]);
    assert_eq!((folders[0].folders, folders[1].folders), (None, Some(0)));
    assert_eq!(refused.unwrap_err(), "That folder cannot be read");
}

#[test]
fn a_folder_names_what_is_inside_and_the_way_to_it() {
    let rig = rig();
    let home = home(&rig);
    assert_eq!(look(&rig, None).unwrap().folders, []);
    project(&home.join("code/Beta"));
    last_used(&home.join("code/Beta"), 70);
    for name in [
        "code/alpha/one",
        "code/alpha/two",
        "code/alpha/.three",
        "code/.x",
        "code/node_modules",
    ] {
        std::fs::create_dir_all(home.join(name)).unwrap();
    }
    std::fs::write(home.join("code/notes.txt"), "secret").unwrap();
    let inside = look(&rig, Some("~/code/")).unwrap();
    let seen = inside
        .folders
        .iter()
        .map(|d| (d.name.as_str(), d.git, d.used, d.folders));
    let want = [
        ("alpha", false, None, Some(2)),
        ("Beta", true, Some(70), Some(0)),
        ("node_modules", false, None, Some(0)),
    ];
    assert_eq!(seen.collect::<Vec<_>>(), want);
    assert_eq!((inside.shown.as_str(), inside.above.len()), ("~/code", 1));
    let deeper = look(&rig, Some(&inside.folders[0].path)).unwrap();
    let above: Vec<(&str, &str)> = deeper
        .above
        .iter()
        .map(|e| (e.name.as_str(), e.path.as_str()))
        .collect();
    let (home, code) = (home.display().to_string(), home.join("code").display().to_string());
    assert_eq!(above, [("~", home.as_str()), ("code", code.as_str())]);
    let top = look(&rig, None).unwrap();
    assert_eq!((top.path, top.shown.as_str(), top.above), (home, "~", Vec::new()));
}

#[test]
fn nothing_outside_the_home_folder_is_opened_by_any_name() {
    let rig = rig();
    let home = home(&rig);
    let away = rig.dir.path().join("away");
    std::fs::create_dir_all(away.join("in")).unwrap();
    std::fs::create_dir_all(home.join("code/real")).unwrap();
    std::fs::create_dir_all(rig.dir.path().join("home-of-another/in")).unwrap();
    for (to, name) in [
        (away.as_path(), "out"),
        (Path::new("../../away"), "code/out"),
        (Path::new("/"), "root"),
        (Path::new(".."), "up"),
        (Path::new("code"), "same"),
        (Path::new("."), "self"),
        (Path::new("nowhere"), "broken"),
        (Path::new("out"), "twice"),
    ] {
        symlink(to, home.join(name)).unwrap();
    }
    let top = look(&rig, None).unwrap();
    let names: Vec<&str> = top.folders.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["code", "same"]);
    assert_eq!(top.folders[1].path, home.join("code").display().to_string());
    assert_eq!(shown(&look(&rig, Some("~/code")).unwrap().folders), ["~/code/real"]);
    assert_eq!(look(&rig, Some("~/same/real")).unwrap().shown, "~/code/real");
    let at = |path: &str| home.join(path).display().to_string();
    for path in [
        "/",
        "",
        "/etc",
        "/not/there",
        "code",
        "..",
        "~/..",
        "~/../away",
        "~/code/../../away",
        "~/code/../code",
        "~root",
        "~/out",
        "~/out/in",
        "~/code/out",
        "~/root/etc",
        "~/up",
        "~/twice",
        away.to_str().unwrap(),
        &format!("{}-of-another", home.display()),
        &at("../away"),
        &at("out"),
    ] {
        let why = look(&rig, Some(path)).unwrap_err();
        assert!(why.starts_with("Only folders in the home folder"), "{path}: {why}");
    }
    assert_eq!(look(&rig, Some("~/gone")).unwrap_err(), "That folder is not there");
}

#[test]
fn a_hidden_folder_or_a_file_is_not_opened_by_name() {
    let rig = rig();
    let home = home(&rig);
    for name in [".keys/in", "code/.git/hooks"] {
        std::fs::create_dir_all(home.join(name)).unwrap();
    }
    std::fs::write(home.join("notes.txt"), "secret").unwrap();
    symlink(home.join(".keys"), home.join("keys")).unwrap();
    assert_eq!(shown(&look(&rig, None).unwrap().folders), ["~/code"]);
    for path in [
        "~/.keys",
        "~/.keys/in",
        "~/.not-there",
        "~/code/.git",
        "~/code/.git/hooks",
        "~/keys",
        "~/keys/in",
    ] {
        let why = look(&rig, Some(path)).unwrap_err();
        assert_eq!(why, "Hidden folders cannot be opened here", "{path}");
    }
    for path in ["~/notes.txt", "~/notes.txt/in"] {
        assert_eq!(look(&rig, Some(path)).unwrap_err(), "That is not a folder", "{path}");
    }
}

#[test]
fn a_folder_that_is_a_project_already_says_which() {
    let rig = rig();
    let home = home(&rig);
    for name in ["one", "two", "three"] {
        project(&home.join(name));
    }
    symlink(home.join("two"), rig.dir.path().join("way")).unwrap();
    let add = |path: PathBuf| match rig.call(ProjectCall::Add {
        path: path.display().to_string(),
    }) {
        Reply::Project { project } => Some(project.id),
        other => panic!("{other:?}"),
    };
    let (one, two) = (add(home.join("one")), add(rig.dir.path().join("way")));
    let by_name = |all: Vec<Dir>| {
        let mut all: Vec<_> = all.into_iter().map(|d| (d.name, d.added)).collect();
        all.sort();
        all
    };
    let want = [
        ("one".to_owned(), one),
        ("three".to_owned(), None),
        ("two".to_owned(), two),
    ];
    assert_eq!(by_name(find(&rig).projects), want);
    assert_eq!(by_name(look(&rig, None).unwrap().folders), want);
}

#[test]
fn adding_an_archived_project_brings_it_back() {
    let rig = rig();
    let at = home(&rig).join("one");
    project(&at);
    let add = || match rig.call(ProjectCall::Add {
        path: at.display().to_string(),
    }) {
        Reply::Project { project } => *project,
        other => panic!("{other:?}"),
    };
    let first = add();
    rig.call(ProjectCall::Archive {
        project: first.id.clone(),
        archived: true,
    });
    assert_eq!(find(&rig).projects[0].added, None);
    let again = add();
    assert_eq!((&again.id, again.archived), (&first.id, false));
    assert_eq!(find(&rig).projects[0].added, Some(first.id));
}

#[test]
fn a_folder_whose_name_ends_in_a_space_is_added_and_not_its_neighbour() {
    let rig = rig();
    let home = home(&rig);
    for name in ["app", "app "] {
        project(&home.join(name));
    }
    let add = |path: String| match rig.call(ProjectCall::Add { path }) {
        Reply::Project { project } => project.path,
        other => panic!("{other:?}"),
    };
    for dir in find(&rig).projects {
        assert_eq!(add(dir.path.clone()), dir.path);
    }
    let typed = home.join("app").display().to_string();
    assert_eq!(add(format!(" {typed}  ")), typed);
    std::fs::remove_dir_all(home.join("app ")).unwrap();
    let gone = rig.session.call(ProjectCall::Add {
        path: format!("{typed} "),
    });
    assert!(gone.unwrap_err().to_string().ends_with("does not exist"));
}

#[test]
fn an_archived_project_that_is_made_or_cloned_again_is_back_in_the_lists() {
    let rig = rig();
    let home = home(&rig);
    let from = rig.dir.path().join("from/app");
    project(&from);
    let parent = home.display().to_string();
    let make = ProjectCall::New {
        name: "app".into(),
        parent: parent.clone(),
        publish: false,
    };
    let clone = ProjectCall::Clone {
        url: from.display().to_string(),
        parent,
    };
    let done = |call: &ProjectCall| match rig.call(call.clone()) {
        Reply::Project { project } => *project,
        other => panic!("{other:?}"),
    };
    let first = done(&make);
    for call in [&make, &clone] {
        rig.call(ProjectCall::Archive {
            project: first.id.clone(),
            archived: true,
        });
        std::fs::remove_dir_all(home.join("app")).unwrap();
        let again = done(call);
        assert_eq!((&again.id, again.archived), (&first.id, false));
    }
}
