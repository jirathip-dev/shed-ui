use crate::rig::{Rig, rig};
use crate::sites::site;
use shed_ui_core::{Action, Project, ProjectCall, Reply};
use shed_ui_forge::publish::{Fresh, create};
use std::path::{Path, PathBuf};
use std::process::Command as Shell;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Shell::new("git").args(args).current_dir(dir).output().unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn bare(rig: &Rig, name: &str) -> PathBuf {
    let at = rig.dir.path().join("far").join(name);
    std::fs::create_dir_all(&at).unwrap();
    git(&at, &["init", "-q", "--bare"]);
    at
}

fn arrived(from: &Path, far: &Path) {
    let branch = git(from, &["symbolic-ref", "HEAD"]);
    assert_eq!(git(from, &["rev-parse", "HEAD"]), git(far, &["rev-parse", &branch]));
}

fn form(rig: &Rig, project: &Project) -> Option<Action> {
    let page = rig.page(&format!("project/{}", project.id));
    page.actions.into_iter().find(|a| a.act == "project.publish")
}

#[test]
fn a_new_project_has_a_first_commit_and_can_start_on_github() {
    let rig = rig();
    let far = bare(&rig, "o/new-app.git");
    rig.gh(&format!("git remote add origin '{}'", far.display()));
    let parent = rig.dir.path().join("made");
    let make = |name: &str, publish| {
        let (name, parent) = (name.to_owned(), parent.display().to_string());
        rig.session.call(ProjectCall::New { name, parent, publish })
    };
    let Ok(Reply::Project { project }) = make("New app", true) else {
        panic!("no project")
    };
    assert!(
        rig.asked()
            .contains("repo create New-app --private --source . --remote origin")
    );
    let at = Path::new(&project.path);
    assert_eq!(std::fs::read_to_string(at.join("README.md")).unwrap(), "# New app\n");
    arrived(at, &far);
    assert!(form(&rig, &project).is_none());
    for bad in ["New app", "../up", ".git", ""] {
        assert!(make(bad, false).is_err(), "{bad}");
    }
    let Ok(Reply::Project { project }) = make("alone", false) else {
        panic!("no project")
    };
    assert_eq!(git(Path::new(&project.path), &["remote"]), "");
}

#[test]
fn a_project_that_is_nowhere_yet_is_published_to_a_site() {
    let rig = rig();
    let answers = [
        ("GET /api/v4/namespaces/team ", r#"{"id": 9}"#),
        (
            "POST /api/v4/projects ",
            r#"{"http_url_to_repo": "https://git.example.com/team/app.git"}"#,
        ),
    ];
    let (web, asked) = site(&rig, answers.to_vec().leak());
    let far = bare(&rig, "team/app.git");
    let remote = rig.dir.path().join("far").display().to_string();
    let args = [
        ("kind", "gitlab"),
        ("web", &web),
        ("remote", &remote),
        ("token", "s3cret"),
    ];
    rig.act("site.save", &args).unwrap();
    let project = rig.project(true);
    let form = form(&rig, &project).unwrap();
    let gitlab = form.inputs[0].options[1].id.clone();
    let args = |name| {
        [
            ("id", project.id.as_str()),
            ("site", gitlab.as_str()),
            ("name", name),
            ("private", "true"),
        ]
    };
    assert!(rig.act("project.publish", &args("--public")).is_err());
    rig.act("project.publish", &args("team/app")).unwrap();
    let dir = Path::new(&project.path);
    arrived(dir, &far);
    assert_eq!(git(dir, &["remote", "get-url", "origin"]), far.display().to_string());
    let said = asked.lock().unwrap().join("\n");
    assert!(
        said.contains(r#""namespace_id":9"#) && said.contains(r#""visibility":"private""#),
        "{said}"
    );
    assert!(rig.act("project.publish", &args("team/app")).is_err());
}

#[test]
fn every_kind_of_site_makes_a_repository_in_its_own_words() {
    let rig = rig();
    let answers: &[_] = &[
        ("GET /api/v1/user ", r#"{"login": "Sam"}"#),
        ("POST /api/v1/user/repos ", r#"{"ssh_url": "git@x:sam/app.git"}"#),
        ("POST /api/v1/orgs/team/repos ", r#"{"ssh_url": "git@x:team/app.git"}"#),
        (
            "POST /2.0/repositories/team/app ",
            r#"{"links": {"clone": [{"name": "https", "href": "https://sam@x/team/app"}, {"name": "ssh", "href": "git@x:team/bucket.git"}]}}"#,
        ),
        (
            "POST /team/shop/_apis/git/repositories?api-version=7.1 ",
            r#"{"sshUrl": "git@x:v3/team/shop/app"}"#,
        ),
        ("POST /api/v1/repos ", "{}"),
    ];
    let (web, asked) = site(&rig, answers);
    let make = |kind: &str, name: &str, remote: &str| {
        let site = shed_ui_forge::Site {
            id: String::new(),
            kind: kind.to_owned(),
            web: web.clone(),
            remote: if remote.is_empty() {
                web.clone()
            } else {
                remote.to_owned()
            },
            token: Some("s3cret".into()),
        };
        let (private, ssh) = (true, true);
        create(&site, &Fresh { name, private, ssh }, "trunk").ok()
    };
    let anvil = format!("{web}/git/app.git");
    for (kind, name, remote, address) in [
        ("gitea", "app", "", Some("git@x:sam/app.git")),
        ("gitea", "sam/app", "", Some("git@x:sam/app.git")),
        ("gitea", "team/app", "", Some("git@x:team/app.git")),
        ("bitbucket", "team/app", "", Some("git@x:team/bucket.git")),
        ("bitbucket", "app", "", None),
        ("azure", "team/shop/app", "", Some("git@x:v3/team/shop/app")),
        ("anvil", "app", "", Some(anvil.as_str())),
        ("anvil", "app", "mini:forge/", Some("mini:forge/app.git")),
        ("anvil", "team/app", "", None),
        ("other", "app", "", None),
    ] {
        assert_eq!(make(kind, name, remote).as_deref(), address, "{kind} {name}");
    }
    let said = asked.lock().unwrap().join("\n");
    assert!(
        said.contains(r#""is_private":true"#) && said.contains(r#""default_branch":"trunk""#),
        "{said}"
    );
}
