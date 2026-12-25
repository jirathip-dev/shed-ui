use std::io::Read as _;
use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::WWW_AUTHENTICATE;
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{Grant, Guest};
use crate::{Error, fail, now};

const PATIENCE: Duration = Duration::from_secs(20);
const LONGEST: u64 = 1 << 20;
const OFFLINE: &str = "offline_access";

/// Where a server lets people in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Door {
    pub enter: Url,
    pub token: Url,
    pub issuer: Option<String>,
    pub scope: Option<String>,
    pub resource: String,
    register: Option<Url>,
    ways: Vec<String>,
}

/// Why there are no tokens, and whether trying again is of no use.
pub struct Refused {
    pub gone: bool,
    pub why: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct About {
    resource: Option<String>,
    authorization_servers: Vec<String>,
    scopes_supported: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Gate {
    issuer: Option<String>,
    authorization_endpoint: String,
    token_endpoint: String,
    registration_endpoint: Option<String>,
    scopes_supported: Vec<String>,
    code_challenge_methods_supported: Vec<String>,
    token_endpoint_auth_methods_supported: Vec<String>,
}

#[derive(Deserialize)]
struct Known {
    client_id: String,
    client_secret: Option<String>,
    token_endpoint_auth_method: Option<String>,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<Value>,
}

/// An address that tokens may go to: encrypted, or on this computer.
pub fn safe(text: &str) -> Result<Url, Error> {
    let url = Url::parse(text).map_err(|_| Error(format!("{text} is not an address")))?;
    let near = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if url.scheme() == "https" || (url.scheme() == "http" && near) {
        return Ok(url);
    }
    fail(format!("Signing in needs an https address, and {text} is not one"))
}

fn client() -> Result<Client, Error> {
    crate::relay::client(false).map_err(Error)
}

fn send(request: RequestBuilder) -> Result<Response, Error> {
    let answer = request.timeout(PATIENCE).header("accept", "application/json").send();
    answer.map_err(|e| Error(format!("The server cannot be reached: {}", e.without_url())))
}

fn json_of<T: DeserializeOwned>(answer: Response) -> Option<T> {
    serde_json::from_reader(answer.take(LONGEST)).ok()
}

fn first<T: DeserializeOwned>(client: &Client, places: impl IntoIterator<Item = Url>) -> Option<T> {
    places.into_iter().find_map(|url| {
        let answer = send(client.get(url)).ok()?;
        answer.status().is_success().then(|| json_of(answer))?
    })
}

fn at(url: &Url, path: &str) -> Url {
    let mut out = url.clone();
    out.set_path(path);
    out.set_query(None);
    out.set_fragment(None);
    out
}

fn param(header: &str, name: &str) -> Option<String> {
    let starts = header.match_indices(name).map(|(at, _)| at);
    starts.into_iter().find_map(|at| {
        let (before, rest) = header.split_at_checked(at)?;
        if !before.is_empty() && !before.ends_with([' ', ',']) {
            return None;
        }
        let rest = rest.strip_prefix(name)?.trim_start().strip_prefix('=')?.trim_start();
        let value = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next(),
            None => rest.split([',', ' ']).next(),
        };
        value.filter(|v| !v.is_empty()).map(str::to_owned)
    })
}

fn knock(client: &Client, server: &Url) -> Result<Option<String>, Error> {
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "shed-ui", "version": env!("CARGO_PKG_VERSION")}}});
    let request = client.post(server.clone()).timeout(PATIENCE);
    let request = request
        .header("accept", "application/json, text/event-stream")
        .json(&hello);
    let answer = request
        .send()
        .map_err(|e| Error(format!("The server cannot be reached: {}", e.without_url())))?;
    if answer.status().is_success() {
        return fail("This server lets agents in without signing in");
    }
    let asks = (answer.status() == StatusCode::UNAUTHORIZED).then(|| answer.headers().get(WWW_AUTHENTICATE));
    Ok(asks.flatten().and_then(|v| v.to_str().ok()).map(str::to_owned))
}

fn resource(server: &Url, about: &About) -> Result<String, Error> {
    let Some(named) = &about.resource else {
        return Ok(server.to_string());
    };
    let url = safe(named)?;
    let within = server.path().starts_with(url.path().trim_end_matches('/'));
    if url.origin() != server.origin() || !within {
        return fail(format!("The server says it is {named}, which is another address"));
    }
    Ok(named.clone())
}

fn issuer(client: &Client, about: &About, server: &Url) -> Result<(Gate, bool), Error> {
    let named = about.authorization_servers.first();
    let place = match named {
        Some(named) => safe(named)?,
        None => at(server, "/"),
    };
    let path = place.path().trim_end_matches('/');
    let places = [
        format!("/.well-known/oauth-authorization-server{path}"),
        format!("/.well-known/openid-configuration{path}"),
        format!("{path}/.well-known/openid-configuration"),
    ];
    if let Some(found) = first::<Gate>(client, places.iter().map(|p| at(&place, p))) {
        return Ok((found, true));
    }
    if named.is_some() {
        return fail("The server does not say how to sign in");
    }
    let old = Gate {
        authorization_endpoint: at(&place, "/authorize").into(),
        token_endpoint: at(&place, "/token").into(),
        registration_endpoint: Some(at(&place, "/register").into()),
        ..Gate::default()
    };
    Ok((old, false))
}

/// Ask a server how a person signs in to it.
pub fn find(server: &str) -> Result<Door, Error> {
    let (server, client) = (safe(server)?, client()?);
    let asks = knock(&client, &server)?;
    let named = asks.as_deref().and_then(|a| param(a, "resource_metadata"));
    let named = named.map(|n| safe(&n)).transpose()?;
    let path = server.path().trim_end_matches('/');
    let near = [path, ""].map(|p| at(&server, &format!("/.well-known/oauth-protected-resource{p}")));
    let about: Option<About> = first(&client, named.into_iter().chain(near));
    let about = about.unwrap_or_default();
    let (site, said) = issuer(&client, &about, &server)?;
    let proofs = &site.code_challenge_methods_supported;
    if !proofs.is_empty() && !proofs.iter().any(|p| p == "S256") {
        return fail("The server's way of signing in is too old to be safe");
    }
    if !said && asks.is_none() {
        return fail("This server has no sign-in. If it needs a key, set its Authorization header");
    }
    let scope = asks.as_deref().and_then(|a| param(a, "scope"));
    let all = || (!about.scopes_supported.is_empty()).then(|| about.scopes_supported.join(" "));
    let mut scope = scope.or_else(all);
    if let Some(scope) = &mut scope
        && site.scopes_supported.iter().any(|s| s == OFFLINE)
        && !scope.split(' ').any(|s| s == OFFLINE)
    {
        scope.push(' ');
        scope.push_str(OFFLINE);
    }
    Ok(Door {
        enter: safe(&site.authorization_endpoint)?,
        token: safe(&site.token_endpoint)?,
        issuer: site.issuer,
        scope,
        resource: resource(&server, &about)?,
        register: site.registration_endpoint.as_deref().map(safe).transpose()?,
        ways: site.token_endpoint_auth_methods_supported,
    })
}

impl Door {
    /// The person's own registration at the server.
    pub fn guest(&self, id: &str, secret: Option<String>) -> Guest {
        let takes = |way: &str| self.ways.iter().any(|w| w == way);
        Guest {
            id: id.to_owned(),
            basic: secret.is_some() && takes("client_secret_basic") && !takes("client_secret_post"),
            secret,
        }
    }

    /// Make shed-ui known to the server; none when it does not take strangers.
    pub fn register(&self, back: &str) -> Result<Option<Guest>, Error> {
        let Some(place) = &self.register else { return Ok(None) };
        let known = ["none", "client_secret_post", "client_secret_basic"];
        let way = known.into_iter().find(|k| self.ways.iter().any(|w| w == k));
        let mut about = json!({
            "client_name": "shed-ui",
            "redirect_uris": [back],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": way.unwrap_or("none"),
        });
        if let (Some(scope), Some(about)) = (&self.scope, about.as_object_mut()) {
            about.insert("scope".to_owned(), scope.as_str().into());
        }
        let answer = send(client()?.post(place.clone()).json(&about))?;
        if !answer.status().is_success() {
            return Ok(None);
        }
        let known: Option<Known> = json_of(answer);
        Ok(known.map(|k| Guest {
            basic: k.client_secret.is_some() && k.token_endpoint_auth_method.as_deref() != Some("client_secret_post"),
            id: k.client_id,
            secret: k.client_secret,
        }))
    }
}

fn coded<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let Ok(mut url) = Url::parse("http://localhost") else {
        return String::new();
    };
    url.query_pairs_mut().extend_pairs(pairs);
    url.query().unwrap_or_default().to_owned()
}

fn plain(text: &str) -> String {
    coded([("", text)]).trim_start_matches('=').to_owned()
}

/// Get tokens for `proof`, at the place and as the guest that `old` names.
pub fn trade(old: &Grant, proof: &[(&str, &str)]) -> Result<Grant, Refused> {
    let soft = |why: String| Refused { gone: false, why };
    let place = safe(&old.at).map_err(|e| soft(e.0))?;
    let (guest, mut pairs) = (&old.guest, proof.to_vec());
    pairs.push(("resource", &old.resource));
    let request = client().map_err(|e| soft(e.0))?.post(place);
    let request = if guest.basic {
        request.basic_auth(plain(&guest.id), guest.secret.as_deref().map(plain))
    } else {
        pairs.push(("client_id", &guest.id));
        pairs.extend(guest.secret.as_deref().map(|s| ("client_secret", s)));
        request
    };
    let request = request.header("content-type", "application/x-www-form-urlencoded");
    let answer = send(request.body(coded(pairs))).map_err(|e| soft(e.0))?;
    let status = answer.status();
    if !status.is_success() {
        let said: Value = json_of(answer).unwrap_or_default();
        let word = |key: &str| said.get(key).and_then(Value::as_str);
        let why = word("error_description").or_else(|| word("error"));
        let why = why.map_or_else(|| format!("The server answered {}", status.as_u16()), str::to_owned);
        let busy = status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::REQUEST_TIMEOUT;
        return Err(Refused {
            gone: status.is_client_error() && !busy,
            why,
        });
    }
    let got: Option<Tokens> = json_of(answer);
    let got = got.ok_or_else(|| soft("The server gave no token".into()))?;
    let lasts = got
        .expires_in
        .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()));
    Ok(Grant {
        token: got.access_token,
        refresh: got.refresh_token.or_else(|| old.refresh.clone()),
        until: lasts.map(|l| now() + l),
        since: now().max(old.since + 1),
        ..old.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_says_where_to_look() {
        let header = r#"Bearer realm="x", error_scope=1, scope="a b",resource_metadata="https://a.test/m", last=c"#;
        let word = |name| param(header, name).unwrap_or_default();
        assert_eq!([word("scope"), word("last")], ["a b", "c"]);
        assert_eq!(word("resource_metadata"), "https://a.test/m");
        assert_eq!(param(header, "metadata"), None);
    }

    #[test]
    fn tokens_go_only_to_safe_places_and_for_the_same_server() {
        assert!(safe("https://a.test/x").is_ok() && safe("http://127.0.0.1:1/").is_ok());
        assert!(safe("http://a.test/").is_err() && safe("ftp://a.test/").is_err());
        let server = Url::parse("https://a.test/mcp/v1").unwrap();
        let named = |name: &str| {
            let about = About {
                resource: Some(name.to_owned()),
                ..About::default()
            };
            resource(&server, &about).is_ok()
        };
        assert!(named("https://a.test/mcp") && named("https://a.test/"));
        assert!(!named("https://b.test/mcp/v1") && !named("https://a.test/other"));
    }

    #[test]
    fn a_form_keeps_what_it_is_given() {
        assert_eq!(coded([("a", "b c&d"), ("e", "é")]), "a=b+c%26d&e=%C3%A9");
        assert_eq!(plain("a:b"), "a%3Ab");
    }
}
