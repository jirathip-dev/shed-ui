mod anvil;
pub mod git;
mod gitea;
mod github;
mod gitlab;
mod rest;

pub use rest::safe_for_token;

use std::path::Path;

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
    Review { how: &'a str, text: &'a str },
    Merge(Merge<'a>),
    Ready,
    Update,
    Close,
    Reopen,
}

/// How to merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Merge<'a> {
    pub how: &'a str,
    pub delete: bool,
    pub auto: bool,
    /// The person said that merging into a guarded branch is meant.
    pub guarded: bool,
}

/// What a person can do to an issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step<'a> {
    Comment(&'a str),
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
    fn check_out(&self, at: &Path, number: u64, branch: &str) -> Result<(), Error>;
    fn issues(&self, kind: &str) -> Result<Vec<Value>, Error>;
    fn issue(&self, number: u64) -> Result<Value, Error>;
    fn report(&self, title: &str, body: &str) -> Result<u64, Error>;
    fn tend(&self, number: u64, step: Step<'_>) -> Result<(), Error>;

    fn ways(&self) -> Ways {
        WAYS
    }

    fn verdicts(&self) -> Ways {
        &[
            ("approve", "Approve"),
            ("comment", "Comment"),
            ("request-changes", "Request changes"),
        ]
    }

    fn tends(&self) -> bool {
        true
    }
}

/// The number at the end of a link.
#[must_use]
pub fn number_in(link: &str) -> Option<u64> {
    let link = link.trim().trim_end_matches('/');
    link.rsplit('/').next()?.parse().ok()
}

/// The kinds of site a person can add.
pub const KINDS: Ways = &[("anvil", "Anvil"), ("gitlab", "GitLab"), ("gitea", "Forgejo or Gitea")];

/// A site a person added.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    pub id: String,
    pub kind: String,
    pub web: String,
    pub remote: String,
    pub token: Option<String>,
}

fn place(address: &str) -> String {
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

fn well_known() -> [Site; 2] {
    let site = |kind: &str, web: &str| Site {
        kind: kind.to_owned(),
        web: web.to_owned(),
        remote: web.to_owned(),
        ..Site::default()
    };
    [
        site("gitlab", "https://gitlab.com"),
        site("gitea", "https://codeberg.org"),
    ]
}

fn on_github(address: &str) -> bool {
    place(address)
        .split('/')
        .next()
        .is_some_and(|host| host.contains("github.com"))
        || address.contains("/github.com/")
}

fn at_site(site: &Site, repo: String) -> Option<Box<dyn Forge>> {
    let rest = rest::Rest::new(site);
    match site.kind.as_str() {
        "anvil" => Some(Box::new(anvil::Anvil { rest, repo })),
        "gitlab" => Some(Box::new(gitlab::Gitlab::new(rest, &repo))),
        "gitea" => Some(Box::new(gitea::Gitea { rest, repo })),
        _ => None,
    }
}

/// The repository that a folder's origin names, on one of `sites` or on a site everyone knows.
#[must_use]
pub fn of(dir: &Path, sites: &[Site], gh: &Path) -> Option<Box<dyn Forge>> {
    let address = git::remote(dir)?;
    let found = sites.iter().chain(&well_known()).find_map(|site| {
        let repo = within(&address, &site.remote)?;
        at_site(site, repo)
    });
    found.or_else(|| {
        if !on_github(&address) {
            return None;
        }
        Some(Box::new(github::Github {
            gh: gh.to_owned(),
            dir: dir.to_owned(),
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
        assert!(on_github("git@github.com-work:o/r.git") && !on_github("https://gitlab.com/github.com"));
    }

    #[test]
    fn a_link_ends_with_its_number() {
        assert_eq!(number_in("https://gitlab.com/a/b/-/merge_requests/12"), Some(12));
        assert_eq!(number_in("https://example.com/a"), None);
    }
}
