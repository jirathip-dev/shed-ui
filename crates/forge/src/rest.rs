use std::sync::OnceLock;
use std::time::Duration;

use reqwest::Method;
use reqwest::blocking::Client;
use reqwest::header::{AUTHORIZATION, HeaderValue};
use reqwest::redirect::Policy;
use serde_json::Value;

use super::{Site, many, text};
use crate::{Error, fail};

/// The web API of a site.
pub struct Rest {
    pub web: String,
    token: Option<String>,
}

fn client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    let make = || {
        Client::builder()
            .user_agent("shed-ui")
            .timeout(Duration::from_secs(30))
            .redirect(Policy::none())
            .build()
            .ok()
    };
    CLIENT.get_or_init(make).as_ref()
}

fn why(status: u16, said: &str) -> String {
    let value: Value = serde_json::from_str(said).unwrap_or_default();
    let reasons = ["/message", "/error", "/error_description"].map(|at| text(&value, at));
    let reason = reasons.into_iter().find(|r| !r.is_empty());
    let listed = || {
        many(&value, "/message")
            .first()
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    match (reason.or_else(listed), status) {
        (_, 401) => "The saved token is missing or no longer good. Set it under Settings, Source control.".to_owned(),
        (Some(reason), _) => reason,
        (None, 404) => "Not found, or this token may not see it".to_owned(),
        (None, _) => format!("The site answered {status}"),
    }
}

/// Whether a token may travel to this address.
#[must_use]
pub fn safe_for_token(web: &str) -> bool {
    let loopback = ["http://127.0.0.1", "http://localhost", "http://[::1]"];
    let after = |start: &str| {
        web.strip_prefix(start)
            .is_some_and(|r| r.is_empty() || r.starts_with([':', '/']))
    };
    web.starts_with("https://") || loopback.into_iter().any(after)
}

impl Rest {
    pub fn new(site: &Site) -> Self {
        let token = site.token.clone().filter(|_| safe_for_token(&site.web));
        Self {
            web: site.web.trim_end_matches('/').to_owned(),
            token,
        }
    }

    pub fn signed(&self) -> bool {
        self.token.is_some()
    }

    pub fn text(&self, method: Method, path: &str, body: Option<&Value>) -> Result<String, Error> {
        let Some(client) = client() else {
            return fail("The network is not available");
        };
        let mut request = client.request(method, format!("{}{path}", self.web));
        if let Some(token) = &self.token {
            let mut value = HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|_| Error("The saved token has characters no token has".into()))?;
            value.set_sensitive(true);
            request = request.header(AUTHORIZATION, value);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().map_err(|e| Error(e.without_url().to_string()))?;
        let status = response.status();
        let said = response.text().map_err(|e| Error(e.without_url().to_string()))?;
        if status.is_success() {
            return Ok(said);
        }
        fail(format!("{}: {}", self.web, why(status.as_u16(), &said)))
    }

    pub fn get(&self, path: &str) -> Result<Value, Error> {
        let said = self.text(Method::GET, path, None)?;
        serde_json::from_str(&said).map_err(|_| Error(format!("{} did not answer as an API", self.web)))
    }

    pub fn list(&self, path: &str) -> Result<Vec<Value>, Error> {
        match self.get(path)? {
            Value::Array(all) => Ok(all),
            _ => fail(format!("{} gave no list", self.web)),
        }
    }

    pub fn send(&self, method: Method, path: &str, body: &Value) -> Result<Value, Error> {
        let said = self.text(method, path, Some(body))?;
        Ok(serde_json::from_str(&said).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_travels_only_encrypted_or_inside_this_computer() {
        assert!(safe_for_token("https://git.example.com") && safe_for_token("http://127.0.0.1:3000"));
        assert!(!safe_for_token("http://git.example.com") && !safe_for_token("http://localhost.example.com"));
    }

    #[test]
    fn a_refusal_says_why_in_the_sites_own_words() {
        assert_eq!(why(409, r#"{"message":["Already exists"]}"#), "Already exists");
        assert_eq!(why(400, r#"{"error":"bad base"}"#), "bad base");
        assert_eq!(why(500, "<html>"), "The site answered 500");
    }
}
