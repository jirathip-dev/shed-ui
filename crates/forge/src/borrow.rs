use std::collections::HashMap;
use std::io::Write as _;
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::{Site, git, well_known};

const GOOD_FOR: Duration = Duration::from_mins(5);

struct Tool {
    kind: &'static str,
    env: &'static str,
    program: &'static str,
    args: &'static [&'static str],
    ask: &'static str,
}

const TOOLS: [Tool; 3] = [
    Tool {
        kind: "gitcafe",
        env: "CAFE_TOKEN",
        program: "cafe",
        args: &["auth", "http", "credential", "--host", "https://git.cafe/api", "get"],
        ask: "protocol=https\nhost=git.cafe\n\n",
    },
    Tool {
        kind: "cursor",
        env: "",
        program: "origin",
        args: &["auth", "token"],
        ask: "",
    },
    Tool {
        kind: "tanstack",
        env: "SRC_TOKEN",
        program: "src",
        args: &["auth", "token", "--hostname", "source.tanstack.com"],
        ask: "",
    },
];

fn answer(program: &str, args: &[&str], ask: &str) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .env("PATH", git::path_var())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(ask.as_bytes()).ok();
    let out = child.wait_with_output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn token_in(said: &str) -> Option<String> {
    let named = said.lines().find_map(|l| l.strip_prefix("password="));
    let token = named.unwrap_or(said).trim();
    (!token.is_empty() && !token.contains(char::is_whitespace)).then(|| token.to_owned())
}

impl Tool {
    fn token(&self) -> Option<String> {
        let set = std::env::var(self.env).ok().and_then(|t| token_in(&t));
        set.or_else(|| token_in(&answer(self.program, self.args, self.ask)?))
    }
}

type Known = HashMap<&'static str, (Instant, Option<String>)>;

fn token(tool: &'static Tool) -> Option<String> {
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, token)) = known.get(tool.kind)
        && at.elapsed() < GOOD_FOR
    {
        return token.clone();
    }
    let token = tool.token();
    known.insert(tool.kind, (Instant::now(), token.clone()));
    token
}

fn usual(site: &Site) -> bool {
    well_known().iter().any(|s| s.kind == site.kind && s.web == site.web)
}

/// The site with the token of its own command line, when the person saved none.
pub fn signed(site: &Site) -> Site {
    let mut site = site.clone();
    if site.token.is_none() && usual(&site) {
        let tool = TOOLS.iter().find(|t| t.kind == site.kind);
        site.token = tool.and_then(token);
    }
    site
}

/// The mail address that the command line of Cursor Origin is signed in with.
pub fn mail_at_origin() -> Option<String> {
    let said = answer("origin", &["auth", "status", "--json"], "")?;
    let said: serde_json::Value = serde_json::from_str(&said).ok()?;
    Some(super::text(&said, "/account/email")).filter(|m| !m.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_read_alone_or_from_a_git_credential() {
        assert_eq!(token_in("abc\n").as_deref(), Some("abc"));
        let credential = "protocol=https\nhost=git.cafe\nusername=sam\npassword=s3cret\n";
        assert_eq!(token_in(credential).as_deref(), Some("s3cret"));
        assert_eq!(token_in("no oauth token found"), None);
        assert_eq!(token_in(""), None);
    }

    #[test]
    fn only_the_sites_own_address_gets_a_borrowed_token() {
        let site = |kind: &str, web: &str| Site {
            kind: kind.into(),
            web: web.into(),
            ..Site::default()
        };
        assert!(usual(&site("gitcafe", "https://git.cafe")));
        assert!(!usual(&site("gitcafe", "https://git.cafe.example.com")));
        assert!(!usual(&site("tanstack", "https://git.cafe")));
        let other = signed(&site("tanstack", "https://code.example.com"));
        assert_eq!(other.token, None);
    }
}
