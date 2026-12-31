use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Json;
use axum::extract::{Request, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, HOST, LOCATION, REFERRER_POLICY};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{LIFE, Level};
use crate::auth::{Pairing, hash, hex, new_token, sealed};
use crate::hub::Hub;
use crate::oauth::{page, plain, proof_of};
use crate::{Error, fail, now};

const SHORT: u64 = 60;
const SAFE: &str = "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'";

struct Grant {
    client: String,
    back: String,
    challenge: String,
    level: Level,
    born: u64,
}

/// The codes with which a person lets an app in.
#[derive(Default)]
pub struct Gate {
    /// Not the ones for devices, which may do more.
    pub codes: Pairing,
    grants: Mutex<BTreeMap<String, Grant>>,
    /// What apps outside can hear of.
    pub log: crate::tidings::Log,
}

#[derive(Serialize, Deserialize)]
struct Client {
    name: String,
    back: Vec<String>,
}

type Said = BTreeMap<String, String>;

fn said(text: &str) -> Said {
    let known = Url::parse(&format!("http://localhost/?{text}"));
    known.map_or_default(|url| url.query_pairs().into_owned().collect())
}

fn of<'a>(said: &'a Said, key: &str) -> &'a str {
    said.get(key).map_or("", String::as_str)
}

/// The address the app reached this service at.
pub fn base(headers: &HeaderMap) -> String {
    let of = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let near = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
    let at = of("x-forwarded-host").or_else(|| of(HOST.as_str()));
    let at = at
        .filter(|h| !h.is_empty() && h.chars().all(near))
        .unwrap_or("127.0.0.1");
    let way = of("x-forwarded-proto").filter(|w| *w == "https").unwrap_or("http");
    format!("{way}://{at}")
}

fn local(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

fn fits(back: &str) -> bool {
    let Ok(url) = Url::parse(back) else { return false };
    match url.scheme() {
        "https" => true,
        "http" => local(&url),
        "javascript" | "data" | "file" | "blob" | "about" | "vbscript" => false,
        _ => back.contains("://"),
    }
}

fn same(known: &str, given: &str) -> bool {
    if known == given {
        return true;
    }
    let (Ok(mut known), Ok(mut given)) = (Url::parse(known), Url::parse(given)) else {
        return false;
    };
    let near = local(&known) && known.scheme() == "http";
    near && known.set_port(None).is_ok() && given.set_port(None).is_ok() && known == given
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let pairs = text.as_bytes().chunks(2);
    pairs
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).ok().filter(|p| p.len() == 2)?, 16).ok())
        .collect()
}

impl Hub {
    fn seal(&self, text: &str) -> String {
        sealed(self.local.as_bytes(), format!("client {text}").as_bytes())
    }

    fn enrolled(&self, given: &Value) -> Result<Value, Error> {
        let back = given.get("redirect_uris").and_then(Value::as_array);
        let back: Vec<String> = back
            .into_iter()
            .flatten()
            .filter_map(|b| b.as_str().map(str::to_owned))
            .collect();
        let sound = |b: &String| b.len() <= 300 && fits(b);
        if back.is_empty() || back.len() > 5 || !back.iter().all(sound) {
            return fail("Name up to five redirect addresses: https, or this computer");
        }
        let name = given.get("client_name").and_then(Value::as_str).unwrap_or_default();
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
        let name = if name.is_empty() { "An app".to_owned() } else { name };
        let client = Client { name, back };
        let text = hex(serde_json::to_string(&client)?.as_bytes());
        Ok(json!({
            "client_id": format!("{text}.{}", self.seal(&text)),
            "client_name": client.name,
            "redirect_uris": client.back,
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code"],
            "response_types": ["code"],
        }))
    }

    fn client(&self, id: &str) -> Result<Client, Error> {
        let known = id.split_once('.').filter(|(text, seal)| self.seal(text) == *seal);
        let known = known.and_then(|(text, _)| serde_json::from_slice(&unhex(text)?).ok());
        known.ok_or_else(|| Error("This app is not known here. Add the server to it again".into()))
    }

    fn requested(&self, said: &Said) -> Result<Client, Error> {
        let client = self.client(of(said, "client_id"))?;
        let back = of(said, "redirect_uri");
        if !client.back.iter().any(|known| same(known, back)) {
            return fail("This app wants to go back to an address it did not name before");
        }
        if of(said, "response_type") != "code" || of(said, "code_challenge_method") != "S256" {
            return fail("This app asks in a way shed-ui does not know");
        }
        if of(said, "code_challenge").len() != 43 {
            return fail("This app sent no proof that the answer is for it");
        }
        Ok(client)
    }

    fn agreed(&self, said: &Said) -> Result<String, Error> {
        self.requested(said)?;
        let level = Level::named(of(said, "level")).ok_or_else(|| Error("Choose what it may do".into()))?;
        self.gate.codes.redeem(of(said, "pairing"), now())?;
        let code = new_token()?;
        let grant = Grant {
            client: of(said, "client_id").to_owned(),
            back: of(said, "redirect_uri").to_owned(),
            challenge: of(said, "code_challenge").to_owned(),
            level,
            born: now(),
        };
        let mut url = Url::parse(&grant.back).map_err(|e| Error(e.to_string()))?;
        url.query_pairs_mut().append_pair("code", &code);
        if let Some(state) = said.get("state") {
            url.query_pairs_mut().append_pair("state", state);
        }
        let mut grants = self.gate.grants.lock().unwrap_or_else(PoisonError::into_inner);
        grants.retain(|_, g| g.born + SHORT > now());
        grants.insert(hash(&code), grant);
        Ok(url.into())
    }

    fn redeemed(&self, said: &Said) -> Result<Value, Error> {
        if of(said, "grant_type") != "authorization_code" {
            return fail("unsupported_grant_type");
        }
        let grant = {
            let mut grants = self.gate.grants.lock().unwrap_or_else(PoisonError::into_inner);
            grants.remove(&hash(of(said, "code")))
        };
        let fits = |g: &Grant| {
            g.born + SHORT > now()
                && g.client == of(said, "client_id")
                && g.back == of(said, "redirect_uri")
                && g.challenge == proof_of(of(said, "code_verifier"))
        };
        let Some(grant) = grant.filter(fits) else {
            return fail("invalid_grant");
        };
        let (_, token) = self.let_in(&self.client(&grant.client)?.name, grant.level, None)?;
        Ok(json!({"access_token": token, "token_type": "Bearer", "expires_in": LIFE}))
    }
}

/// What a client reads to learn who lets it in.
pub async fn resource(headers: HeaderMap) -> Json<Value> {
    let base = base(&headers);
    Json(json!({
        "resource": format!("{base}/mcp"),
        "resource_name": "shed-ui",
        "authorization_servers": [base],
        "bearer_methods_supported": ["header"],
    }))
}

/// Where an app registers, sends the person, and fetches its token.
pub async fn about(headers: HeaderMap) -> Json<Value> {
    let base = base(&headers);
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/outside/enter"),
        "token_endpoint": format!("{base}/outside/token"),
        "registration_endpoint": format!("{base}/outside/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
    }))
}

/// An app makes itself known. Its id holds everything about it, so nothing is kept.
pub async fn register(State(hub): State<Arc<Hub>>, Json(given): Json<Value>) -> Response {
    match hub.enrolled(&given) {
        Ok(client) => (StatusCode::CREATED, Json(client)).into_response(),
        Err(e) => {
            let why = json!({"error": "invalid_redirect_uri", "error_description": e.0});
            (StatusCode::BAD_REQUEST, Json(why)).into_response()
        }
    }
}

fn guarded(status: StatusCode, body: Html<String>) -> Response {
    let rules = [
        (CONTENT_SECURITY_POLICY, SAFE),
        (REFERRER_POLICY, "no-referrer"),
        (CACHE_CONTROL, "no-store"),
    ];
    (status, rules, body).into_response()
}

fn form(host: &str, client: &Client, said: &Said, trouble: &str) -> Html<String> {
    let kept = said.iter().filter(|(k, _)| *k != "pairing" && *k != "level");
    let kept: Vec<String> = kept
        .map(|(k, v)| format!("<input type=hidden name=\"{}\" value=\"{}\">", plain(k), plain(v)))
        .collect();
    let levels: Vec<String> = Level::ALL
        .iter()
        .map(|(_, id, name, about)| {
            let on = if *id == "ask" { " checked" } else { "" };
            format!("<label><input type=radio name=level value={id}{on}><span><b>{name}</b><small>{about}</small></span></label>")
        })
        .collect();
    let back = Url::parse(of(said, "redirect_uri"));
    let back = back.map_or_default(|url| {
        let at = url.host_str().unwrap_or_default().to_owned();
        if at.is_empty() {
            format!("{}:", url.scheme())
        } else {
            at
        }
    });
    let look = ":root{color-scheme:light dark;font:15px system-ui}body{display:grid;place-content:center;\
        min-height:90vh;margin:0 24px}main{max-width:380px}h1{font-size:20px;margin:0}p,small{opacity:.7}\
        label{display:flex;gap:10px;margin:12px 0}small{display:block}input[name=pairing]{width:100%;font:inherit;\
        padding:9px;box-sizing:border-box;text-transform:uppercase}button{font:inherit;padding:9px 18px;margin-top:14px}\
        [role=alert]{color:#c81e1e;opacity:1}";
    let trouble = if trouble.is_empty() {
        String::new()
    } else {
        format!("<p role=alert>{}</p>", plain(trouble))
    };
    Html(format!(
        "<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content=\"width=device-width\">\
         <title>shed-ui</title><style>{look}</style><main><h1>Let {} use shed-ui on {}?</h1>\
         <p>It goes back to {}. It may do this for 30 days, or until you remove it.</p>{trouble}\
         <form method=post>{}{}<p>Make a code in shed-ui under Settings, Devices and other apps, and enter it here.</p>\
         <input name=pairing aria-label=Code autocomplete=off autofocus required><button>Allow</button></form></main>",
        plain(&client.name),
        plain(host),
        plain(&back),
        kept.join(""),
        levels.join("")
    ))
}

/// Ask the person whether an app may in.
pub async fn enter(State(hub): State<Arc<Hub>>, request: Request) -> Response {
    let said = said(request.uri().query().unwrap_or_default());
    match hub.requested(&said) {
        Ok(client) => guarded(StatusCode::OK, form(&hub.config.called(), &client, &said, "")),
        Err(e) => guarded(StatusCode::BAD_REQUEST, page("That did not work", &e.0)),
    }
}

/// The person's answer.
pub async fn given(State(hub): State<Arc<Hub>>, body: String) -> Response {
    let said = said(&body);
    let client = match hub.requested(&said) {
        Ok(client) => client,
        Err(e) => return guarded(StatusCode::BAD_REQUEST, page("That did not work", &e.0)),
    };
    let own = Arc::clone(&hub);
    let kept = said.clone();
    let done = tokio::task::spawn_blocking(move || own.agreed(&kept)).await;
    match done.unwrap_or_else(|_| fail("That did not work")) {
        Ok(back) => (StatusCode::SEE_OTHER, [(LOCATION, back)]).into_response(),
        Err(e) => guarded(StatusCode::FORBIDDEN, form(&hub.config.called(), &client, &said, &e.0)),
    }
}

/// An app fetches its token.
pub async fn ticket(State(hub): State<Arc<Hub>>, body: String) -> Response {
    let done = tokio::task::spawn_blocking(move || hub.redeemed(&said(&body))).await;
    let (status, answer) = match done.unwrap_or_else(|_| fail("server_error")) {
        Ok(token) => (StatusCode::OK, token),
        Err(e) => (StatusCode::BAD_REQUEST, json!({"error": e.0})),
    };
    (status, [(CACHE_CONTROL, "no-store")], Json(answer)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_goes_back_to_a_safe_address_it_named() {
        for good in [
            "https://app.example.com/back",
            "http://127.0.0.1:4000/x",
            "cursor://mcp/back",
        ] {
            assert!(fits(good), "{good}");
        }
        for bad in [
            "http://app.example.com/back",
            "javascript:alert(1)",
            "data:text/html,x",
            "/back",
            "",
        ] {
            assert!(!fits(bad), "{bad}");
        }
        assert!(same("http://localhost:1/cb", "http://localhost:2/cb"));
        assert!(!same("http://localhost:1/cb", "http://localhost:2/other"));
        assert!(!same("https://a.example.com/cb", "https://a.example.com:8443/cb"));
    }

    #[test]
    fn the_address_comes_from_the_request_and_holds_nothing_else() {
        let at = |pairs: &[(&'static str, &str)]| {
            let mut headers = HeaderMap::new();
            for (name, value) in pairs {
                headers.insert(*name, value.parse().unwrap());
            }
            base(&headers)
        };
        assert_eq!(at(&[("host", "127.0.0.1:7795")]), "http://127.0.0.1:7795");
        let far = [
            ("host", "127.0.0.1:7795"),
            ("x-forwarded-host", "mac.example.ts.net"),
            ("x-forwarded-proto", "https"),
        ];
        assert_eq!(at(&far), "https://mac.example.ts.net");
        assert_eq!(at(&[("host", "a\"b/c")]), "http://127.0.0.1");
    }
}
