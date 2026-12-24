use serde::{Deserialize, Serialize};

const AGENT: &str = include_str!("agent.js");

/// What an agent wants done in the browser beside its thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Work {
    Open {
        url: String,
    },
    Look,
    Press {
        at: u64,
        name: String,
    },
    Type {
        at: u64,
        name: String,
        text: String,
        enter: bool,
    },
    Choose {
        at: u64,
        name: String,
        text: String,
    },
    Scroll {
        by: i64,
    },
    Run {
        script: String,
    },
    Back,
    Reload,
    Picture,
}

/// One piece of work for the first app that takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub thread: String,
    /// The site the page must still be on.
    pub on: Option<String>,
    pub work: Work,
}

/// What came of a [`Job`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Did {
    pub url: String,
    pub text: String,
    /// An uploaded picture.
    pub upload: Option<String>,
    pub error: Option<String>,
}

impl Work {
    /// The script that does this inside a page, when a script does it.
    #[must_use]
    pub fn script(&self) -> Option<String> {
        match self {
            Self::Open { .. } | Self::Back | Self::Reload | Self::Picture => None,
            Self::Run { script } => Some(format!(
                "(() => {{ try {{ const v = ({script}\n); return typeof v === 'string' ? v : JSON.stringify(v) ?? String(v); }} \
                 catch (e) {{ return `\\u0000${{e.message || e}}`; }} }})()"
            )),
            _ => serde_json::to_string(self).ok().map(|ask| format!("{AGENT}({ask})")),
        }
    }

    /// Whether the page may go on loading after this.
    #[must_use]
    pub const fn moves(&self) -> bool {
        !matches!(self, Self::Look | Self::Picture | Self::Scroll { .. })
    }
}

impl Did {
    /// What a script ended with: text, or a failure after a NUL.
    #[must_use]
    pub fn said(text: Result<String, String>) -> Self {
        let failed = |why: &str| Self {
            error: Some(why.to_owned()),
            ..Self::default()
        };
        match text {
            Ok(text) => text.strip_prefix('\0').map(failed).unwrap_or(Self {
                text,
                ..Self::default()
            }),
            Err(why) => failed(&why),
        }
    }
}

/// The part of an address that says whose page it is.
#[must_use]
pub fn site(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    let web = matches!(scheme, "http" | "https") && !host.is_empty();
    web.then(|| format!("{scheme}://{}", host.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_the_real_host_of_an_address() {
        assert_eq!(site("https://Example.com/a?b").as_deref(), Some("https://example.com"));
        assert_eq!(
            site("https://good.test@evil.test/x").as_deref(),
            Some("https://evil.test")
        );
        assert_eq!(site("http://localhost:3000").as_deref(), Some("http://localhost:3000"));
        for other in ["file:///etc/hosts", "about:blank", "javascript:1", "https://"] {
            assert_eq!(site(other), None, "{other}");
        }
    }

    #[test]
    fn text_for_a_page_cannot_leave_its_quotes() {
        let work = Work::Type {
            at: 2,
            name: "Go".into(),
            text: "\"); alert(1) //".into(),
            enter: false,
        };
        let script = work.script().unwrap();
        assert!(script.ends_with(r#"({"do":"type","at":2,"name":"Go","text":"\"); alert(1) //","enter":false})"#));
        assert_eq!(Did::said(Ok("\0No".into())).error.as_deref(), Some("No"));
        assert_eq!(Did::said(Ok("Yes".into())).text, "Yes");
    }
}
