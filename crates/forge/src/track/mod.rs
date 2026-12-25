mod adf;
mod jira;
mod linear;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rest::Rest;
use crate::{Error, Site, Ways, Words, fail};

/// The trackers a person can connect.
pub const TRACKERS: Ways = &[("jira", "Jira"), ("linear", "Linear")];

const LINEAR: &str = "https://api.linear.app";

/// A tracker a person connected. Its issues belong to teams or projects, here called groups.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tracker {
    pub id: String,
    pub kind: String,
    pub web: String,
    /// The workspace or the site, as its links name it.
    pub name: String,
    /// For Jira the email of the account and the token, with a colon between.
    pub token: String,
}

/// Something to say on an issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Remark<'a> {
    pub text: &'a str,
    /// On a service desk, whether the customer sees it.
    pub open: bool,
}

pub trait Track: Send {
    fn name(&self) -> &'static str;
    fn place(&self) -> Result<String, Error>;
    fn groups(&self) -> Result<Vec<(String, String)>, Error>;
    fn issues(&self, group: &str, kind: &str) -> Result<Vec<Value>, Error>;
    fn issue(&self, key: &str) -> Result<Value, Error>;
    fn report(&self, group: &str, title: &str, body: &str) -> Result<String, Error>;
    fn say(&self, key: &str, remark: Remark<'_>) -> Result<(), Error>;
    fn go(&self, key: &str, state: &str) -> Result<(), Error>;
    fn edit(&self, key: &str, words: Words<'_>) -> Result<(), Error>;
}

/// The address of a tracker's API, from what a person typed.
pub fn address(kind: &str, typed: &str) -> Result<String, Error> {
    let typed = typed.trim().trim_end_matches('/');
    if typed.contains("://") {
        let parts: Vec<&str> = typed.split('/').take(3).collect();
        return Ok(parts.join("/"));
    }
    match (kind, typed) {
        ("linear", _) => Ok(LINEAR.to_owned()),
        (_, "") => fail("Say which site, such as team.atlassian.net"),
        (_, site) => {
            let host = site.split('/').next().unwrap_or(site);
            Ok(if host.contains('.') {
                format!("https://{host}")
            } else {
                format!("https://{host}.atlassian.net")
            })
        }
    }
}

/// Whether this has the form of an issue's key, such as ENG-12.
#[must_use]
pub fn is_key(said: &str) -> bool {
    let Some((group, number)) = said.rsplit_once('-') else {
        return false;
    };
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    !group.is_empty() && group.chars().all(word) && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
}

impl Tracker {
    #[must_use]
    pub fn open(&self) -> Option<Box<dyn Track>> {
        let rest = Rest::new(&Site {
            kind: self.kind.clone(),
            web: self.web.clone(),
            token: Some(self.token.clone()),
            ..Site::default()
        });
        match self.kind.as_str() {
            "jira" => Some(Box::new(jira::Jira { rest })),
            "linear" => Some(Box::new(linear::Linear { rest })),
            _ => None,
        }
    }

    /// The key of the issue a link names, when it is one of this tracker's.
    #[must_use]
    pub fn key_in(&self, link: &str) -> Option<String> {
        let start = match self.kind.as_str() {
            "linear" => format!("https://linear.app/{}/issue/", self.name),
            _ => format!("{}/browse/", self.web),
        };
        let key = link.trim().strip_prefix(&start)?.split(['/', '?', '#']).next()?;
        is_key(key).then(|| key.to_ascii_uppercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_read_the_way_people_write_it() {
        for typed in [
            "acme",
            "acme.atlassian.net",
            "https://acme.atlassian.net/jira/projects",
            "acme.atlassian.net/",
        ] {
            assert_eq!(address("jira", typed).unwrap(), "https://acme.atlassian.net", "{typed}");
        }
        assert_eq!(address("linear", "").unwrap(), LINEAR);
        assert!(address("jira", " ").is_err());
    }

    #[test]
    fn a_link_gives_the_key_only_to_its_own_tracker() {
        let linear = Tracker {
            kind: "linear".into(),
            name: "acme".into(),
            ..Tracker::default()
        };
        let link = "https://linear.app/acme/issue/eng-12/fix-login";
        assert_eq!(linear.key_in(link).as_deref(), Some("ENG-12"));
        assert_eq!(linear.key_in("https://linear.app/other/issue/ENG-12"), None);
        let jira = Tracker {
            kind: "jira".into(),
            web: "https://acme.atlassian.net".into(),
            ..Tracker::default()
        };
        assert_eq!(
            jira.key_in("https://acme.atlassian.net/browse/WEB-3?x=1").as_deref(),
            Some("WEB-3")
        );
        assert!(!is_key("12") && !is_key("ENG-") && !is_key("a/b-1") && is_key("A1_B-7"));
    }
}
