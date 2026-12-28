pub mod account;
mod anvil;
mod azure;
mod bitbucket;
mod borrow;
pub mod changes;
mod cursor;
mod datacenter;
pub mod extent;
pub mod fit;
pub mod git;
mod gitcafe;
mod gitea;
mod github;
mod gitlab;
pub mod history;
pub mod ignored;
pub mod parcel;
mod patched;
pub mod publish;
pub mod rebase;
mod rest;
mod tanstack;
mod trailers;

pub use rest::safe_for_token;

use std::path::Path;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A failure told to the person as it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self(format!("json: {e}"))
    }
}

fn fail<T>(why: impl Into<String>) -> Result<T, Error> {
    Err(Error(why.into()))
}

/// What a person can do to a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move<'a> {
    Comment(&'a str),
    Review {
        how: &'a str,
        text: &'a str,
        notes: &'a [Note],
        head: Option<&'a str>,
    },
    Merge(Merge<'a>),
    Edit(Words<'a>),
    Base(&'a str),
    Ask {
        add: &'a [String],
        drop: &'a [String],
    },
    Allow,
    Ready,
    Update,
    Close,
    Reopen,
}

/// New words for a pull request or an issue; without a text it keeps the one it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Words<'a> {
    pub title: &'a str,
    pub body: Option<&'a str>,
}

impl Words<'_> {
    fn under(self, title: &str, body: &str) -> Value {
        let mut out = Value::Object(serde_json::Map::new());
        set(&mut out, title, self.title);
        if let Some(text) = self.body {
            set(&mut out, body, text);
        }
        out
    }
}

/// Something to say on a line of a pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub path: String,
    /// The path before the change, when it is another one.
    pub was: Option<String>,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

impl Note {
    fn line(&self) -> u32 {
        self.new.or(self.old).unwrap_or_default()
    }
}

fn together(text: &str, notes: &[Note]) -> String {
    let notes = notes
        .iter()
        .map(|n| format!("**`{}:{}`**\n\n{}", n.path, n.line(), n.text));
    let all: Vec<String> = std::iter::once(text.to_owned()).chain(notes).collect();
    all.join("\n\n").trim().to_owned()
}

fn decision(reviews: &[Value]) -> &'static str {
    let has = |state: &str| reviews.iter().any(|r| got(r, "/state") == state);
    if has("CHANGES_REQUESTED") {
        "CHANGES_REQUESTED"
    } else if has("APPROVED") {
        "APPROVED"
    } else {
        ""
    }
}

/// How to merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Merge<'a> {
    pub how: &'a str,
    pub delete: bool,
    pub auto: bool,
    /// The person said that merging into a guarded branch is meant.
    pub guarded: bool,
    /// The newest commit the person knows of.
    pub head: Option<&'a str>,
    pub said: Said,
}

/// What the commit of a merge says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    Whole,
    Bare,
}

/// What not every site does with a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Can {
    Ask,
    Base,
    Allow,
    Bare,
    Revert,
    Ready,
    Update,
    Close,
    Reopen,
    Wait,
    Drop,
}

/// What a person can do to an issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step<'a> {
    Comment(&'a str),
    Edit(Words<'a>),
    Close,
    Reopen,
}

pub type Ways = &'static [(&'static str, &'static str)];

pub const WAYS: Ways = &[
    ("squash", "Squash into one commit"),
    ("merge", "Merge commit"),
    ("rebase", "Rebase"),
];

/// A repository on a site; every answer has the shape the GitHub command line gives.
pub trait Forge: Send {
    fn name(&self) -> &'static str;
    fn pulls(&self, kind: &str) -> Result<Vec<Value>, Error>;
    fn pull(&self, number: u64) -> Result<Value, Error>;
    fn diff(&self, number: u64) -> Result<String, Error>;
    fn change(&self, number: u64, step: Move<'_>) -> Result<(), Error>;
    fn propose(&self, branch: &str, title: &str, body: &str) -> Result<String, Error>;
    fn standing(&self, link: Option<&str>, branch: &str) -> Option<Value>;

    fn head_of(&self, number: u64, _branch: &str) -> String {
        format!("refs/pull/{number}/head")
    }

    fn check_out(&self, at: &Path, number: u64, branch: &str) -> Result<(), Error> {
        git::take(at, &self.head_of(number, branch), branch)
    }

    fn remarks(&self, _number: u64) -> Result<Vec<Value>, Error> {
        Ok(Vec::new())
    }

    fn answer(&self, _number: u64, _thread: &str, _text: &str) -> Result<(), Error> {
        fail("This site takes no replies")
    }

    fn revert(&self, _number: u64) -> Result<String, Error> {
        fail("This site cannot take a pull request back. Ask a thread to do it")
    }

    fn issues(&self, _kind: &str) -> Result<Vec<Value>, Error> {
        Ok(Vec::new())
    }

    fn issue(&self, _number: u64) -> Result<Value, Error> {
        fail(format!("{} keeps no issues", self.name()))
    }

    fn report(&self, _title: &str, _body: &str) -> Result<u64, Error> {
        fail(format!("{} keeps no issues", self.name()))
    }

    fn tend(&self, _number: u64, _step: Step<'_>) -> Result<(), Error> {
        fail(format!("{} keeps no issues", self.name()))
    }

    fn ways(&self) -> Ways {
        WAYS
    }

    fn merges_stacks(&self) -> bool {
        true
    }

    fn verdicts(&self) -> Ways {
        &[
            ("approve", "Approve"),
            ("comment", "Comment"),
            ("request-changes", "Request changes"),
        ]
    }

    fn can(&self) -> &'static [Can] {
        &[
            Can::Ask,
            Can::Base,
            Can::Ready,
            Can::Update,
            Can::Close,
            Can::Reopen,
            Can::Wait,
            Can::Drop,
        ]
    }
}

/// The number at the end of a link.
#[must_use]
pub fn number_in(link: &str) -> Option<u64> {
    let link = link.trim().trim_end_matches('/');
    link.rsplit('/').next()?.parse().ok()
}

/// The kinds of site a person can add.
pub const KINDS: Ways = &[
    ("anvil", "Anvil"),
    ("azure", "Azure DevOps"),
    ("bitbucket", "Bitbucket"),
    ("datacenter", "Bitbucket Data Center"),
    ("cursor", "Cursor Origin"),
    ("gitea", "Forgejo or Gitea"),
    ("gitcafe", "GitCafe"),
    ("gitlab", "GitLab"),
    ("tanstack", "TanStack Source"),
];

/// A site a person added.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    pub id: String,
    pub kind: String,
    pub web: String,
    pub remote: String,
    pub token: Option<String>,
}

/// The host and path of a repository, the same for every way to write its address.
#[must_use]
pub fn place(address: &str) -> String {
    let address = address.trim();
    let (host, path) = if let Some((_, rest)) = address.split_once("://") {
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host = host.rsplit('@').next().unwrap_or(host);
        (host.split(':').next().unwrap_or(host), path)
    } else {
        let bare = address.split_once('@').map_or(address, |(_, rest)| rest);
        let cut = bare.find([':', '/']).unwrap_or(bare.len());
        let (host, path) = bare.split_at(cut);
        (host, path.get(1..).unwrap_or_default())
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let joined = format!("{}/{path}", host.to_lowercase());
    joined.trim_end_matches('/').to_owned()
}

fn within(address: &str, start: &str) -> Option<String> {
    let start = place(start);
    let rest = place(address);
    let rest = rest.strip_prefix(&start)?.strip_prefix('/')?;
    (!start.is_empty() && !rest.is_empty()).then(|| rest.to_owned())
}

fn well_known() -> [Site; 7] {
    let site = |kind: &str, web: &str| Site {
        kind: kind.to_owned(),
        web: web.to_owned(),
        remote: web.to_owned(),
        ..Site::default()
    };
    [
        site("gitlab", "https://gitlab.com"),
        site("gitea", "https://codeberg.org"),
        site("bitbucket", "https://bitbucket.org"),
        site("azure", "https://dev.azure.com"),
        site("gitcafe", "https://git.cafe"),
        site("tanstack", "https://source.tanstack.com"),
        Site {
            remote: "https://origin.cursor.com".to_owned(),
            ..site("cursor", cursor::WEB)
        },
    ]
}

/// How the git addresses of a site start, when the person does not say.
#[must_use]
pub fn usual_remote(web: &str) -> String {
    let known = well_known().into_iter().find(|s| s.web == web);
    known.map_or_else(|| web.to_owned(), |s| s.remote)
}

fn on_github(address: &str) -> bool {
    place(address)
        .split('/')
        .next()
        .is_some_and(|host| host.contains("github.com"))
        || address.contains("/github.com/")
}

fn at_site(site: &Site, dir: &Path, repo: String) -> Option<Box<dyn Forge>> {
    let site = &borrow::signed(site);
    let rest = rest::Rest::new(site);
    match site.kind.as_str() {
        "anvil" => Some(Box::new(anvil::Anvil { rest, repo })),
        "azure" => Some(Box::new(azure::Azure::new(rest, dir, &repo)?)),
        "bitbucket" => Some(Box::new(bitbucket::Bitbucket::new(site, &repo))),
        "gitlab" => Some(Box::new(gitlab::Gitlab::new(rest, &repo))),
        "cursor" => Some(Box::new(cursor::Cursor::new(site, &repo))),
        "datacenter" => Some(Box::new(datacenter::DataCenter::new(rest, dir, &repo))),
        "gitcafe" => Some(Box::new(gitcafe::GitCafe::new(rest, dir, &repo))),
        "gitea" => Some(Box::new(gitea::Gitea { rest, repo })),
        "tanstack" => Some(Box::new(tanstack::TanStack::new(rest, dir, &repo))),
        _ => None,
    }
}

fn origin(dir: &Path) -> Option<String> {
    let address = git::remote(dir)?;
    Some(azure::usual(&address).unwrap_or(address))
}

/// The web address of the repository that a folder's origin names.
#[must_use]
pub fn web(dir: &Path, sites: &[Site]) -> Option<String> {
    let address = origin(dir)?;
    let known = sites.iter().cloned().chain(well_known());
    let mut found = known.filter_map(|site| {
        let repo = within(&address, &site.remote)?;
        let repo = match site.kind.as_str() {
            "datacenter" => datacenter::path(&repo),
            "tanstack" => format!("@{}", tanstack::bare(&repo)),
            _ => repo,
        };
        Some(format!("{}/{repo}", site.web.trim_end_matches('/')))
    });
    found.next().or_else(|| {
        let place = place(&address);
        let (_, repo) = place.split_once('/')?;
        on_github(&address).then(|| format!("https://github.com/{repo}"))
    })
}

/// The page of the app that a link into a repository names, without the project: `pull/7` or `issue/7`.
#[must_use]
pub fn page_in(web: &str, link: &str) -> Option<String> {
    let plain = |t: &str| t.replace("%20", " ").to_lowercase();
    let (web, link) = (plain(web), plain(link));
    let rest = link.strip_prefix(&web)?.strip_prefix('/')?;
    let mut words = rest.split(['/', '?', '#']).filter(|w| *w != "-");
    let (kind, number) = (words.next()?, words.next()?.parse::<u64>().ok()?);
    let page = match kind {
        "pull" | "pulls" | "merge_requests" | "pull-requests" | "pullrequest" => "pull",
        "issues" => return Some(format!("issue/{number}")),
        _ => return None,
    };
    let tab = match words.next() {
        Some("files" | "changes" | "diffs" | "diff") => "/files",
        Some("commits") => "/commits",
        Some("checks" | "pipelines") => "/checks",
        _ => "",
    };
    Some(format!("{page}/{number}{tab}"))
}

/// The repository that a folder's origin names, on one of `sites` or on a site everyone knows.
#[must_use]
pub fn of(dir: &Path, sites: &[Site], gh: &account::Gh) -> Option<Box<dyn Forge>> {
    let address = origin(dir)?;
    let found = sites.iter().chain(&well_known()).find_map(|site| {
        let repo = within(&address, &site.remote)?;
        at_site(site, dir, repo)
    });
    found.or_else(|| {
        if !on_github(&address) {
            return None;
        }
        Some(Box::new(github::Github {
            gh: gh.clone(),
            dir: dir.to_owned(),
            key: OnceLock::new(),
        }))
    })
}

/// The text at a JSON pointer, or nothing.
pub fn text(value: &Value, at: &str) -> String {
    value.pointer(at).and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn got(value: &Value, at: &str) -> Value {
    value.pointer(at).cloned().unwrap_or_default()
}

fn set(value: &mut Value, key: &str, to: impl Into<Value>) {
    if let Value::Object(all) = value {
        all.insert(key.to_owned(), to.into());
    }
}

fn with(mut value: Value, key: &str, to: impl Into<Value>) -> Value {
    set(&mut value, key, to);
    value
}

pub fn number(value: &Value, at: &str) -> u64 {
    value.pointer(at).and_then(Value::as_u64).unwrap_or(0)
}

pub fn yes(value: &Value, at: &str) -> bool {
    value.pointer(at).and_then(Value::as_bool).unwrap_or(false)
}

pub fn many<'a>(value: &'a Value, at: &str) -> &'a [Value] {
    value.pointer(at).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn person(from: &Value, at: &str) -> Value {
    serde_json::json!({"login": text(from, at)})
}

fn people(from: &Value, at: &str) -> Vec<Value> {
    let name = |v: &Value| v.as_str().map_or_else(|| text(v, "/username"), str::to_owned);
    let all = many(from, at).iter().map(name);
    all.map(|name| serde_json::json!({"login": name})).collect()
}

fn checked(run: &Value) -> &'static str {
    let end = text(run, "/conclusion");
    match text(run, "/status").as_str() {
        "completed" if matches!(end.as_str(), "success" | "neutral" | "skipped" | "stale") => "SUCCESS",
        "completed" | "failing" => "FAILURE",
        _ => "PENDING",
    }
}

/// When something at a JSON pointer happened, in seconds since 1970.
pub fn time(value: &Value, at: &str) -> u64 {
    let found = value.pointer(at);
    if let Some(seconds) = found.and_then(Value::as_u64) {
        return seconds;
    }
    let stamp: Result<jiff::Timestamp, _> = text(value, at).parse();
    stamp.map_or(0, |t| u64::try_from(t.as_second()).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_write_a_git_address_names_the_same_place() {
        for address in [
            "https://git.example.com/group/app.git",
            "https://user:secret@git.example.com:3000/group/app",
            "ssh://git@Git.Example.com:2222/group/app.git",
            "git@git.example.com:group/app.git",
        ] {
            assert_eq!(place(address), "git.example.com/group/app", "{address}");
        }
        assert_eq!(within("forge:git/app.git", "forge:git/").as_deref(), Some("app"));
        assert_eq!(within("https://example.com.evil.net/a/b", "https://example.com"), None);
        assert_eq!(
            within("git@gitlab.com:a/b/c.git", "https://gitlab.com").as_deref(),
            Some("a/b/c")
        );
        assert_eq!(usual_remote("https://git.example.com"), "https://git.example.com");
        assert_eq!(usual_remote(cursor::WEB), "https://origin.cursor.com");
        assert!(on_github("git@github.com-work:o/r.git") && !on_github("https://gitlab.com/github.com"));
    }

    #[test]
    fn a_link_into_a_repository_names_a_page() {
        let web = "https://git.example.com/group/app";
        for (rest, page) in [
            ("/pull/7", Some("pull/7")),
            ("/pull/7/files#r12", Some("pull/7/files")),
            ("/-/merge_requests/7/diffs", Some("pull/7/files")),
            ("/pull-requests/7/commits", Some("pull/7/commits")),
            ("/-/issues/7?a=b", Some("issue/7")),
            ("/issues/new", None),
            ("/blob/main/7", None),
            ("-two/pull/7", None),
        ] {
            assert_eq!(page_in(web, &format!("{web}{rest}")).as_deref(), page, "{rest}");
        }
        let spaced = page_in(
            "https://dev.azure.com/team/Web App/_git/site",
            "https://dev.azure.com/team/Web%20App/_git/site/pullrequest/3",
        );
        assert_eq!(spaced.as_deref(), Some("pull/3"));
    }

    #[test]
    fn a_link_ends_with_its_number() {
        assert_eq!(number_in("https://gitlab.com/a/b/-/merge_requests/12"), Some(12));
        assert_eq!(number_in("https://example.com/a"), None);
    }
}
