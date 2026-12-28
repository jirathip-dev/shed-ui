use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};
use shed_ui_core::web::escaped;

use super::account::Gh;
use super::parcel::WHO;
use super::rest::Rest;
use super::{Site, bitbucket, cursor, git, gitcafe, many, tanstack, text};
use crate::{Error, fail};

/// A repository that is not on its site yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fresh<'a> {
    /// With the owner in front, or without for one's own.
    pub name: &'a str,
    pub private: bool,
    pub ssh: bool,
}

impl<'a> Fresh<'a> {
    fn parts(&self) -> Result<(Option<&'a str>, &'a str), Error> {
        let whole = self.name.trim().trim_matches('/');
        let (owner, name) = match whole.rsplit_once('/') {
            Some((owner, name)) => (Some(owner), name),
            None => (None, whole),
        };
        let bad = name.is_empty() || whole.starts_with('-') || name.starts_with(['.', '-']);
        if bad || whole.chars().any(char::is_control) || owner.is_some_and(str::is_empty) {
            return fail("Name it like app, or team/app for someone else's place");
        }
        Ok((owner, name))
    }

    fn owned(&self, how: &str) -> Result<(&'a str, &'a str), Error> {
        match self.parts()? {
            (Some(owner), name) => Ok((owner, name)),
            _ => fail(format!("This site needs {how}")),
        }
    }

    fn address(&self, said: &Value, https: &str, ssh: &str) -> String {
        text(said, if self.ssh { ssh } else { https })
    }
}

fn gitlab(rest: &Rest, fresh: &Fresh<'_>) -> Result<String, Error> {
    let (owner, name) = fresh.parts()?;
    let seen = if fresh.private { "private" } else { "public" };
    let mut ask = json!({"name": name, "path": name, "visibility": seen});
    if let Some(owner) = owner {
        let group = rest.get(&format!("/api/v4/namespaces/{}", escaped(owner)))?;
        super::set(&mut ask, "namespace_id", super::got(&group, "/id"));
    }
    let said = rest.send(Method::POST, "/api/v4/projects", &ask)?;
    Ok(fresh.address(&said, "/http_url_to_repo", "/ssh_url_to_repo"))
}

fn gitea(rest: &Rest, fresh: &Fresh<'_>) -> Result<String, Error> {
    let (owner, name) = fresh.parts()?;
    let own = match owner {
        Some(owner) => text(&rest.get("/api/v1/user")?, "/login").eq_ignore_ascii_case(owner),
        None => true,
    };
    let at = match owner.filter(|_| !own) {
        Some(owner) => format!("/api/v1/orgs/{}/repos", escaped(owner)),
        None => "/api/v1/user/repos".to_owned(),
    };
    let said = rest.send(Method::POST, &at, &json!({"name": name, "private": fresh.private}))?;
    Ok(fresh.address(&said, "/clone_url", "/ssh_url"))
}

fn bitbucket(site: &Site, fresh: &Fresh<'_>) -> Result<String, Error> {
    let (owner, name) = fresh.owned("the workspace too, such as team/app")?;
    let at = format!("/2.0/repositories/{}/{}", escaped(owner), escaped(name));
    let rest = Rest::new(&bitbucket::api(site));
    let said = rest.send(Method::POST, &at, &json!({"scm": "git", "is_private": fresh.private}))?;
    let way = if fresh.ssh { "ssh" } else { "https" };
    let mut ways = many(&said, "/links/clone").iter();
    let found = ways.find(|w| text(w, "/name") == way);
    Ok(found.map_or_else(String::new, |w| git::plain(&text(w, "/href"))))
}

fn datacenter(rest: &Rest, fresh: &Fresh<'_>) -> Result<String, Error> {
    let (project, name) = fresh.owned("the project too, such as TEAM/app")?;
    let at = format!("/rest/api/latest/projects/{}/repos", escaped(project));
    let ask = json!({"name": name, "scmId": "git", "public": !fresh.private});
    let said = rest.send(Method::POST, &at, &ask)?;
    let mut ways = many(&said, "/links/clone").iter();
    let found = ways.find(|w| (text(w, "/name") == "ssh") == fresh.ssh);
    let known = found.map_or_default(|w| text(w, "/href"));
    Ok(if fresh.ssh { known } else { git::plain(&known) })
}

fn azure(rest: &Rest, fresh: &Fresh<'_>) -> Result<String, Error> {
    let (owner, name) = fresh.owned("the organization and project too, such as team/shop/app")?;
    let front: Vec<String> = owner.split('/').map(escaped).collect();
    let at = format!("/{}/_apis/git/repositories?api-version=7.1", front.join("/"));
    let said = rest.send(Method::POST, &at, &json!({"name": name}))?;
    Ok(git::plain(&fresh.address(&said, "/remoteUrl", "/sshUrl")))
}

fn tanstack(rest: &Rest, fresh: &Fresh<'_>) -> Result<String, Error> {
    let (owner, name) = fresh.owned("the owner too, such as team/app")?;
    if fresh.ssh {
        return fail("TanStack Source is reached over HTTPS only");
    }
    let owner = tanstack::bare(owner);
    let seen = if fresh.private { "private" } else { "public" };
    let ask = json!({"name": name, "owner": owner, "visibility": seen});
    let said = rest.send(Method::POST, "/api/v1/repos", &ask)?;
    let known = text(&said, "/cloneUrl");
    if known.is_empty() {
        return Ok(format!("{}/@{owner}/{name}.git", rest.web));
    }
    Ok(known)
}

fn gitcafe(rest: &Rest, fresh: &Fresh<'_>, branch: &str) -> Result<String, Error> {
    let (owner, name) = fresh.owned("the owner too, such as team/app")?;
    let seen = if fresh.private { "private" } else { "public" };
    let ask = json!({"name": name, "requestKey": gitcafe::wish(), "visibility": seen, "defaultBranch": branch});
    let mut said = rest.send(Method::POST, &format!("/api/orgs/{}/repos", escaped(owner)), &ask)?;
    let [owner, id] = ["/owner", "/repoId"].map(|at| text(&said, at));
    for _ in 0..30 {
        match text(&said, "/state").as_str() {
            "complete" => {
                let host = rest.web.split_once("://").map_or("", |(_, host)| host);
                let front = if fresh.ssh {
                    format!("ssh@{host}:")
                } else {
                    format!("{}/", rest.web)
                };
                return Ok(format!("{front}{owner}/{}.git", text(&said, "/name")));
            }
            "blocked" => return fail("GitCafe blocked the new repository. Look at it there"),
            _ => std::thread::sleep(Duration::from_secs(1)),
        }
        said = rest.get(&format!("/api/orgs/{}/admissions/{}", escaped(&owner), escaped(&id)))?;
    }
    fail("GitCafe is still making the repository. Look at it there")
}

fn cursor(site: &Site, fresh: &Fresh<'_>) -> Result<String, Error> {
    let (owner, name) = fresh.owned("the owner too, such as team/app")?;
    if !fresh.private || fresh.ssh {
        return fail("Repositories on Cursor Origin are private and reached over HTTPS");
    }
    let rest = Rest::new(&cursor::api(site));
    let at = format!("/v1/origin/repos/{}", escaped(owner));
    let said = rest.send(Method::POST, &at, &json!({"name": name}))?;
    let shut = rest.send(
        Method::PATCH,
        &format!("{at}/{}", escaped(name)),
        &json!({"visibility": "private"}),
    );
    if shut.is_err() {
        return fail(format!(
            "{owner}/{name} was made, but could not be made private: your team can see it. Change that on cursor.com"
        ));
    }
    Ok(text(&said, "/cloneUrl"))
}

fn anvil(site: &Site, rest: &Rest, fresh: &Fresh<'_>, branch: &str) -> Result<String, Error> {
    let (owner, name) = fresh.parts()?;
    if owner.is_some() {
        return fail("Anvil has no owners. Give the name alone");
    }
    let ask = json!({"name": name, "default_branch": branch, "actor": "shed-ui"});
    rest.send(Method::POST, "/api/v1/repos", &ask)?;
    Ok(format!("{}/git/{name}.git", site.web.trim_end_matches('/')))
}

/// Make an empty repository on a site, with `branch` as the one others start from. Returns its git address.
pub fn create(site: &Site, fresh: &Fresh<'_>, branch: &str) -> Result<String, Error> {
    let rest = Rest::new(site);
    let made = match site.kind.as_str() {
        "anvil" => anvil(site, &rest, fresh, branch)?,
        "azure" => azure(&rest, fresh)?,
        "bitbucket" => bitbucket(site, fresh)?,
        "cursor" => cursor(site, fresh)?,
        "datacenter" => datacenter(&rest, fresh)?,
        "gitcafe" => gitcafe(&rest, fresh, branch)?,
        "gitea" => gitea(&rest, fresh)?,
        "gitlab" => gitlab(&rest, fresh)?,
        "tanstack" => tanstack(&rest, fresh)?,
        _ => return fail("This site takes no new repositories"),
    };
    let start = site.remote.trim_end_matches('/');
    if start != site.web.trim_end_matches('/') {
        let rest = super::place(&made);
        let rest = rest.split_once('/').map_or("", |(_, path)| path);
        let name = rest
            .strip_prefix("git/")
            .filter(|_| site.kind == "anvil")
            .unwrap_or(rest);
        let joint = if start.ends_with(':') { "" } else { "/" };
        return Ok(format!("{start}{joint}{name}.git"));
    }
    if made.is_empty() {
        return fail(format!("{} made it, but gave no address", site.web));
    }
    Ok(made)
}

/// Make an empty repository on GitHub and call it the folder's origin.
pub fn create_on_github(dir: &Path, gh: &Gh, fresh: &Fresh<'_>) -> Result<(), Error> {
    fresh.parts()?;
    let seen = if fresh.private { "--private" } else { "--public" };
    let key = gh.key_for(fresh.name.trim());
    let env: Vec<(&str, &str)> = key.iter().map(|k| ("GH_TOKEN", k.as_str())).collect();
    let gh = gh.path.display().to_string();
    let args = [
        "repo",
        "create",
        fresh.name.trim(),
        seen,
        "--source",
        ".",
        "--remote",
        "origin",
    ];
    let (ok, _, err) = git::run_with(dir, &gh, &args, &env)?;
    if ok { Ok(()) } else { fail(err.trim()) }
}

/// Name the address that a folder pushes to and pulls from.
pub fn set_origin(dir: &Path, address: &str) -> Result<(), Error> {
    git::git(dir, &["remote", "add", "--", "origin", address]).map(drop)
}

fn fill(at: &Path, name: &str, env: &[(&str, &str)]) -> Result<(), Error> {
    git::git_with(at, &["init", "--quiet"], env)?;
    std::fs::write(at.join("README.md"), format!("# {name}\n"))?;
    git::add_all(at, &[], env)?;
    let ident = |who: &str| git::git_with(at, &["var", &format!("GIT_{who}_IDENT")], env);
    let unknown = |who: &str| ident(who).map_or(true, |known| known.contains("<>"));
    let missing = ["AUTHOR", "COMMITTER"].map(|who| (who, unknown(who)));
    let lacks = |key: &str| missing.iter().any(|(who, gone)| *gone && key.contains(who));
    let own = WHO.into_iter().filter(|(key, _)| lacks(key));
    let env: Vec<(&str, &str)> = env.iter().copied().chain(own).collect();
    git::git_with(at, &["commit", "-m", "Start"], &env).map(drop)
}

/// Make a folder with a repository, a README and a first commit in it.
pub fn start(name: &str, parent: &Path) -> Result<PathBuf, Error> {
    let name = name.trim();
    if name.is_empty() || name.starts_with(['.', '-']) || name.contains(['/', '\\', ':']) {
        return fail("Name it without slashes, and not with a dot in front");
    }
    std::fs::create_dir_all(parent)?;
    let at = parent.join(name);
    if at.exists() {
        return fail(format!("{} already exists", at.display()));
    }
    std::fs::create_dir(&at)?;
    if let Err(why) = fill(&at, name, &[]) {
        std::fs::remove_dir_all(&at)?;
        return Err(why);
    }
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_commit_needs_no_name_but_takes_the_one_git_knows() {
        let by = |key: &str, value: &str| {
            let dir = tempfile::tempdir().unwrap();
            let env = [
                ("HOME", "/nowhere"),
                ("XDG_CONFIG_HOME", "/nowhere"),
                ("GIT_CONFIG_NOSYSTEM", "1"),
                ("GIT_CONFIG_COUNT", "3"),
                ("GIT_CONFIG_KEY_0", "user.useConfigOnly"),
                ("GIT_CONFIG_VALUE_0", "true"),
                ("GIT_CONFIG_KEY_1", "user.name"),
                ("GIT_CONFIG_VALUE_1", "sam"),
                ("GIT_CONFIG_KEY_2", key),
                ("GIT_CONFIG_VALUE_2", value),
            ];
            fill(dir.path(), "app", &env).unwrap();
            git::git(dir.path(), &["log", "--format=%an %ae %cn"]).unwrap()
        };
        assert_eq!(by("user.email", "sam@example.com"), "sam sam@example.com sam\n");
        assert_eq!(by("author.email", "sam@example.com"), "sam sam@example.com shed-ui\n");
        assert_eq!(
            by("committer.email", "sam@example.com"),
            "shed-ui shed-ui@localhost sam\n"
        );
        assert_eq!(by("user.other", ""), "shed-ui shed-ui@localhost shed-ui\n");
    }

    #[test]
    fn a_name_is_split_into_its_owner_and_itself() {
        let parts = |name| {
            let (private, ssh) = (true, false);
            Fresh { name, private, ssh }.parts().ok()
        };
        assert_eq!(parts("app"), Some((None, "app")));
        assert_eq!(parts(" team/shop/app "), Some((Some("team/shop"), "app")));
        for bad in ["", "/", "--public", "team/-x", "team/.git", "a\nb"] {
            assert_eq!(parts(bad), None, "{bad:?}");
        }
    }
}
