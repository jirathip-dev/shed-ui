use crate::applets::Agent;
use crate::rig::{Rig, rig, ring, rows, until};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::{Reply, ThreadCall};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

type Fields = BTreeMap<String, String>;

struct Site {
    url: String,
    good: Mutex<(u32, u32)>,
    strangers: bool,
    trades: Mutex<Vec<Fields>>,
}

impl Site {
    fn open(rig: &Rig, strangers: bool) -> Arc<Self> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let site = Arc::new(Self {
            url: format!("http://{}", listener.local_addr().unwrap()),
            good: Mutex::new((1, 1)),
            strangers,
            trades: Mutex::default(),
        });
        let app = Router::new()
            .route("/mcp", post(mcp))
            .route("/meta", get(meta))
            .route("/.well-known/oauth-authorization-server/in", get(issuer))
            .route("/register", post(register))
            .route("/token", post(token))
            .with_state(Arc::clone(&site));
        rig.runtime.spawn(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(listener, app).await
        });
        site
    }

    fn trades(&self) -> usize {
        self.trades.lock().unwrap().len()
    }
}

async fn mcp(State(site): State<Arc<Site>>, headers: HeaderMap, Json(said): Json<Value>) -> Response {
    let good = format!("Bearer a{}", site.good.lock().unwrap().0);
    if headers.get("authorization").is_none_or(|v| *v != *good) {
        let way = format!(
            "Bearer error=\"invalid_token\", resource_metadata=\"{}/meta\", scope=\"notes\"",
            site.url
        );
        return (StatusCode::UNAUTHORIZED, [("www-authenticate", way)]).into_response();
    }
    match said.get("id") {
        Some(id) => Json(json!({"jsonrpc": "2.0", "id": id, "result": {"by": good}})).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

async fn meta(State(site): State<Arc<Site>>) -> Json<Value> {
    let url = &site.url;
    Json(json!({"resource": format!("{url}/mcp"), "authorization_servers": [format!("{url}/in")]}))
}

async fn issuer(State(site): State<Arc<Site>>) -> Json<Value> {
    let url = &site.url;
    let mut about = json!({
        "issuer": format!("{url}/in"),
        "authorization_endpoint": format!("{url}/authorize?tenant=1"),
        "token_endpoint": format!("{url}/token"),
        "scopes_supported": ["notes", "offline_access"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none", "client_secret_basic"],
    });
    if site.strangers {
        about["registration_endpoint"] = format!("{url}/register").into();
    }
    Json(about)
}

async fn register(Json(about): Json<Value>) -> Response {
    assert_eq!(about["client_name"], "shed-ui");
    assert_eq!(about["token_endpoint_auth_method"], "none");
    (StatusCode::CREATED, Json(json!({"client_id": "guest"}))).into_response()
}

async fn token(State(site): State<Arc<Site>>, headers: HeaderMap, body: String) -> Response {
    let mut fields = asked(&format!("?{body}"));
    if let Some(way) = headers.get("authorization") {
        fields.insert("way".into(), way.to_str().unwrap().to_owned());
    }
    let mut good = site.good.lock().unwrap();
    let renews = fields.get("refresh_token").is_none_or(|r| *r == format!("r{}", good.1));
    site.trades.lock().unwrap().push(fields);
    if !renews {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "invalid_grant"}))).into_response();
    }
    good.1 += 1;
    let (token, renew) = (format!("a{}", good.0), format!("r{}", good.1));
    Json(json!({"access_token": token, "refresh_token": renew, "token_type": "Bearer", "expires_in": 3600}))
        .into_response()
}

fn added(rig: &Rig, site: &Site) {
    rig.shed.answer(Method::SecretSet, json!({}));
    rig.shed.answer(Method::SecretRm, json!({}));
    let docs = json!({"notes": {"url": format!("{}/mcp", site.url)}});
    rig.act("tool.paste", &[("json", &docs.to_string())]).unwrap();
}

fn asked(link: &str) -> Fields {
    let words = link.split_once('?').unwrap().1;
    let url = reqwest::Url::parse(&format!("http://localhost/?{words}")).unwrap();
    url.query_pairs().into_owned().collect()
}

fn tag(rig: &Rig) -> String {
    let page = rig.page("tools");
    rows(&page)[0].tags.first().map_or_default(|t| t.text.clone())
}

fn hello(agent: &mut Agent) -> Value {
    agent.hear("initialize", &json!({"capabilities": {}}))
}

fn opened(rig: &Rig, id: &str, card: String) -> String {
    let answer = ThreadCall::Answer {
        thread: id.to_owned(),
        approval: card,
        asking: None,
        choice: "fill".into(),
    };
    let Reply::Outcome { outcome } = rig.call(answer) else {
        panic!()
    };
    let form = outcome.ask.unwrap();
    let args: Vec<(&str, &str)> = form.args.iter().map(|a| (a.key.as_str(), a.value.as_str())).collect();
    rig.act(&form.act, &args).unwrap().link.unwrap()
}

#[test]
fn a_person_signs_in_from_the_card_and_the_agent_stays_in() {
    let rig = rig();
    let site = Site::open(&rig, true);
    added(&rig, &site);
    let id = rig.start(&rig.project(false), false).id;
    let refused = hello(&mut Agent::of(&rig, &id));
    assert!(refused["error"]["message"].as_str().unwrap().contains("has to sign in"));
    let card = until("the card", || rig.detail(&id).approval);
    assert_eq!(card.tool, "notes needs you to sign in");
    rig.finish(&id, "Fix the login page", "Done");
    let words = asked(&opened(&rig, &id, card.id));
    assert_eq!((words["tenant"].as_str(), words["client_id"].as_str()), ("1", "guest"));
    assert_eq!(
        (words["scope"].as_str(), words["code_challenge_method"].as_str()),
        ("notes offline_access", "S256")
    );
    assert_eq!(tag(&rig), "Waiting for your browser");

    let there = [
        ("name", "notes"),
        ("address", "http://127.0.0.1:1/signed-in?state=no&code=c"),
    ];
    assert!(rig.act("tool.finish", &there).is_err());
    let back = format!("http://127.0.0.1:1/signed-in?state={}&code=c0de", words["state"]);
    rig.act("tool.finish", &[("name", "notes"), ("address", &back)])
        .unwrap();
    assert!(
        rig.act("tool.finish", &[("name", "notes"), ("address", &back)])
            .is_err()
    );
    let first = site.trades.lock().unwrap()[0].clone();
    assert_eq!((first["code"].as_str(), first["code_verifier"].len()), ("c0de", 64));
    assert_eq!(first["resource"], format!("{}/mcp", site.url));
    assert_eq!(tag(&rig), "Signed in");
    until("no card", || rig.detail(&id).approval.is_none().then_some(()));

    rig.call(ThreadCall::Send {
        thread: id.clone(),
        text: "Again".into(),
        files: Vec::new(),
        now: false,
    });
    let mut agent = Agent::again(&rig, &id, 1);
    assert_eq!(hello(&mut agent)["result"]["by"], "Bearer a1");
    site.good.lock().unwrap().0 = 2;
    assert_eq!(agent.ask("tools/list", &json!({}))["by"], "Bearer a2");
    let mut late = Agent::again(&rig, &id, 1);
    assert_eq!(hello(&mut late)["result"]["by"], "Bearer a2");
    assert_eq!(site.trades(), 2);

    *site.good.lock().unwrap() = (3, 9);
    assert!(agent.hear("tools/list", &json!({}))["error"].is_object());
    until("the next card", || rig.detail(&id).approval);
    assert_ne!(tag(&rig), "Signed in");
}

#[test]
fn a_server_that_takes_no_strangers_gets_the_persons_own_client() {
    let rig = rig();
    let site = Site::open(&rig, false);
    added(&rig, &site);
    let server = [("name", "notes")];
    let outcome = rig.act("tool.enter", &server).unwrap();
    assert!(outcome.link.is_none() && outcome.text.unwrap().contains("/signed-in"));
    assert_eq!(outcome.ask.unwrap().inputs.len(), 2);
    let own = [("name", "notes"), ("client", "mine"), ("secret", "a:b")];
    let link = rig.act("tool.enter", &own).unwrap().link.unwrap();
    let port = rig.url.rsplit_once(':').unwrap().1;
    let words = asked(&link);
    assert_eq!(words["redirect_uri"], format!("http://127.0.0.1:{port}/signed-in"));
    let seen = browse(&rig, &format!("/signed-in?state={}&code=c", words["state"]));
    assert!(seen.contains("Signed in to notes"), "{seen}");
    assert_eq!(site.trades.lock().unwrap()[0]["way"], "Basic bWluZTphJTNBYg==");
    assert_eq!(tag(&rig), "Signed in");
    rig.act("tool.leave", &server).unwrap();
    assert_eq!(tag(&rig), "");
    ring();
}

fn browse(rig: &Rig, path: &str) -> String {
    use std::io::{Read as _, Write as _};
    let host = rig.url.trim_start_matches("http://");
    let mut line = std::net::TcpStream::connect(host).unwrap();
    write!(line, "GET {path} HTTP/1.1\r\nhost: {host}\r\nconnection: close\r\n\r\n").unwrap();
    let mut seen = String::new();
    line.read_to_string(&mut seen).unwrap();
    seen
}
