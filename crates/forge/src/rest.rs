use std::sync::OnceLock;
use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderValue, LOCATION};
use reqwest::redirect::Policy;
use reqwest::{Method, StatusCode};
use serde_json::Value;
use shed_ui_core::web::escaped;

use super::{Site, many, text};
use crate::{Error, fail};

const PARTS: usize = 10;

/// The web API of a site.
pub struct Rest {
    pub web: String,
    token: Option<String>,
    way: Way,
}

enum Way {
    Bearer,
    Named(String),
    Bare,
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
    let places = [
        "/errors/0/vetoes/0/detailedMessage",
        "/message",
        "/message/0",
        "/error/message",
        "/error",
        "/error_description",
        "/errors/0/message",
        "/errorMessages/0",
        "/detail",
        "/title",
    ];
    let reason = places.map(|at| text(&value, at)).into_iter().find(|r| !r.is_empty());
    let listed = || {
        let fields = value.get("errors")?.as_object()?;
        let said = fields.iter().filter_map(|(f, w)| Some(format!("{f}: {}", w.as_str()?)));
        Some(said.collect::<Vec<_>>().join(", ")).filter(|s| !s.is_empty())
    };
    match (reason.or_else(listed), status) {
        (_, 203 | 302 | 401) => {
            "The saved token is missing or no longer good. Set it under Settings, Source control.".to_owned()
        }
        (Some(reason), _) => reason,
        (None, 404) => "Not found, or this token may not see it".to_owned(),
        (None, _) => format!("The site answered {status}"),
    }
}

fn secret(value: &str) -> Result<HeaderValue, Error> {
    let mut value =
        HeaderValue::from_str(value).map_err(|_| Error("The saved token has characters no token has".into()))?;
    value.set_sensitive(true);
    Ok(value)
}

/// Do something with every item, several at the same time, and keep their order.
pub fn side_by_side<T: Send, F: Fn(&Value) -> Option<T> + Sync>(items: &[Value], work: F) -> Vec<Option<T>> {
    let work = &work;
    let mut out = Vec::new();
    for some in items.chunks(16) {
        std::thread::scope(|scope| {
            let going: Vec<_> = some.iter().map(|item| scope.spawn(move || work(item))).collect();
            out.extend(going.into_iter().map(|t| t.join().ok().flatten()));
        });
    }
    out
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
        let (way, token) = match (site.kind.as_str(), token) {
            ("azure", token) => (Way::Named(String::new()), token),
            ("linear", token) => (Way::Bare, token),
            ("bitbucket" | "jira", Some(both)) => match both.split_once(':') {
                Some((name, token)) => (Way::Named(name.to_owned()), Some(token.to_owned())),
                None => (Way::Bearer, Some(both)),
            },
            (_, token) => (Way::Bearer, token),
        };
        Self {
            web: site.web.trim_end_matches('/').to_owned(),
            token,
            way,
        }
    }

    pub fn signed(&self) -> bool {
        self.token.is_some()
    }

    fn request(&self, method: Method, path: &str) -> Result<RequestBuilder, Error> {
        let Some(client) = client() else {
            return fail("The network is not available");
        };
        let mut request = client.request(method, format!("{}{path}", self.web));
        if let Some(token) = &self.token {
            request = match &self.way {
                Way::Named(name) => request.basic_auth(name, Some(token)),
                Way::Bearer => request.header(AUTHORIZATION, secret(&format!("Bearer {token}"))?),
                Way::Bare => request.header(AUTHORIZATION, secret(token)?),
            };
        }
        Ok(request)
    }

    pub fn text(&self, method: Method, path: &str, body: Option<&Value>) -> Result<String, Error> {
        let mut request = self.request(method, path)?;
        if let Some(body) = body {
            request = request.json(body);
        }
        self.said(request)
    }

    /// Change something by a list of steps, as Azure DevOps wants it.
    pub fn edit(&self, method: Method, path: &str, steps: &Value) -> Result<Value, Error> {
        let request = self.request(method, path)?;
        let request = request.header(CONTENT_TYPE, "application/json-patch+json");
        let said = self.said(request.body(steps.to_string()))?;
        Ok(serde_json::from_str(&said).unwrap_or_default())
    }

    /// An answer as plain text, where the site would rather give JSON.
    pub fn plain(&self, path: &str) -> Result<String, Error> {
        self.said(self.request(Method::GET, path)?.header(ACCEPT, "text/plain"))
    }

    /// What the head of an answer says under a name.
    pub fn header(&self, path: &str, name: &str) -> Option<String> {
        let response = self.request(Method::GET, path).ok()?.send().ok()?;
        let said = response.headers().get(name)?.to_str().ok()?;
        Some(said.to_owned()).filter(|s| !s.is_empty())
    }

    /// The list at `key` of an answer.
    pub fn inside(&self, path: &str, key: &str) -> Result<Vec<Value>, Error> {
        Ok(many(&self.get(path)?, key).to_vec())
    }

    fn follow(&self, response: Response) -> Result<Response, Error> {
        let to = response.headers().get(LOCATION).and_then(|v| v.to_str().ok());
        let near = to
            .map(|to| to.strip_prefix(&self.web).unwrap_or(to))
            .filter(|p| p.starts_with('/') && !p.starts_with("//"));
        let Some(path) = near.filter(|_| response.status().is_redirection()) else {
            return Ok(response);
        };
        let request = self.request(Method::GET, path)?;
        request.send().map_err(|e| Error(e.without_url().to_string()))
    }

    fn said(&self, request: RequestBuilder) -> Result<String, Error> {
        let response = request.send().map_err(|e| Error(e.without_url().to_string()))?;
        let response = self.follow(response)?;
        let status = response.status();
        let said = response.text().map_err(|e| Error(e.without_url().to_string()))?;
        if status.is_success() && status != StatusCode::NON_AUTHORITATIVE_INFORMATION {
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

    /// Everything of a list that comes in parts: `ask` names the next part, which an answer gives at `next`.
    pub fn all(&self, path: &str, key: &str, (ask, next): (&str, &str)) -> Result<Vec<Value>, Error> {
        let joint = if path.contains('?') { '&' } else { '?' };
        let (mut out, mut at) = (Vec::new(), path.to_owned());
        let mut last = String::new();
        for _ in 0..PARTS {
            let said = self.get(&at)?;
            out.extend_from_slice(many(&said, key));
            let more = match said.pointer(next) {
                Some(Value::String(more)) => more.clone(),
                Some(Value::Number(more)) => more.to_string(),
                _ => String::new(),
            };
            if more.is_empty() || more == last {
                break;
            }
            at = format!("{path}{joint}{ask}={}", escaped(&more));
            last = more;
        }
        Ok(out)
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
        assert_eq!(why(400, r#"{"errorMessages":["No such project"]}"#), "No such project");
        assert_eq!(
            why(400, r#"{"errorMessages":[],"errors":{"summary":"Too long"}}"#),
            "summary: Too long"
        );
        assert_eq!(why(500, "<html>"), "The site answered 500");
    }
}
