use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use crate::outside::enter;
use crate::rig::{Rig, rig, ring, rows, until};
use reqwest::blocking::{Client, Response};
use serde_json::{Value, json};

const FIRST: &str = "whsec_AAECAwQFBgcICQoLDA0ODxAREhMUFRYX";
const SECOND: &str = "whsec_FxYVFBMSERAPDg0MCwoJCAcGBQQDAgEA";

fn open(rig: &Rig, token: &str, method: &str, params: &Value) -> Response {
    let body = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});
    let name = params["name"].as_str().unwrap_or_default();
    let call = Client::builder().no_proxy().build().unwrap();
    let call = call.post(format!("{}/mcp", rig.url)).bearer_auth(token);
    call.header("mcp-name", name).json(&body).send().unwrap()
}

fn say(rig: &Rig, token: &str, method: &str, params: &Value) -> Value {
    open(rig, token, method, params).json().unwrap()
}

fn poll(rig: &Rig, token: &str, name: &str, cursor: &Value) -> Value {
    let asked = json!({"name": name, "cursor": cursor});
    say(rig, token, "events/poll", &asked)["result"].clone()
}

struct Lines(BufReader<Response>);

impl Lines {
    fn next(&mut self) -> Option<Value> {
        let mut line = String::new();
        while self.0.read_line(&mut line).unwrap() > 0 {
            if let Some(data) = line.strip_prefix("data: ") {
                return Some(serde_json::from_str(data).unwrap());
            }
            line.clear();
        }
        None
    }
}

#[derive(Clone, Debug)]
struct Got {
    head: String,
    body: Value,
}

impl Got {
    fn head(&self, name: &str) -> &str {
        let named = |l: &'_ str| l.to_ascii_lowercase().starts_with(&format!("{name}: "));
        let line = self.head.lines().find(|l| named(l)).unwrap();
        line.split_once(": ").unwrap().1
    }
}

struct Receiver {
    url: String,
    got: Arc<Mutex<Vec<Got>>>,
}

impl Receiver {
    fn new(echo: bool, mut answers: Vec<u16>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/hook", listener.local_addr().unwrap().port());
        let got = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&got);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = BufReader::new(stream.unwrap());
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    stream.read_line(&mut head).unwrap();
                }
                let size = head.lines().find_map(|l| l.strip_prefix("content-length: ")).unwrap();
                let mut body = vec![0; size.parse().unwrap()];
                stream.read_exact(&mut body).unwrap();
                let body: Value = serde_json::from_slice(&body).unwrap();
                let test = body["type"] == "verification";
                let said = if test && echo { body.to_string() } else { "{}".into() };
                let code = if test || answers.is_empty() {
                    200
                } else {
                    answers.remove(0)
                };
                let out = format!(
                    "HTTP/1.1 {code} x\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{said}",
                    said.len()
                );
                kept.lock().unwrap().push(Got { head, body });
                stream.get_mut().write_all(out.as_bytes()).unwrap();
                ring();
            }
        });
        Self { url, got }
    }

    fn wait(&self, count: usize) -> Vec<Got> {
        until("a call", || {
            Some(self.got.lock().unwrap().clone()).filter(|g| g.len() >= count)
        })
    }

    fn wish(&self, secret: &str) -> Value {
        json!({"name": "thread.run_settled", "delivery": {"mode": "webhook", "url": self.url, "secret": secret}})
    }
}

fn worked(rig: &Rig) -> String {
    let id = rig.start(&rig.project(false), false).id;
    rig.finish(&id, "Fix the login page", "Fixed");
    id
}

#[test]
fn an_app_learns_what_it_can_hear_of_and_polls_for_it() {
    let rig = rig();
    let token = enter(&rig, "read");
    let about = say(&rig, &token, "server/discover", &json!({}))["result"].clone();
    let part = &about["capabilities"]["extensions"]["io.modelcontextprotocol/events"];
    assert!(part.is_object() && about["resultType"] == "complete", "{about}");
    let all = say(&rig, &token, "events/list", &json!({}))["result"]["events"].clone();
    assert!(
        all.as_array()
            .unwrap()
            .iter()
            .any(|e| e["name"] == "thread.run_settled")
    );

    let start = poll(&rig, &token, "thread.run_settled", &Value::Null);
    assert_eq!(start["events"], json!([]));
    let id = worked(&rig);
    let news = until("the news", || {
        let news = poll(&rig, &token, "thread.run_settled", &start["cursor"]);
        (news["events"] != json!([])).then_some(news)
    });
    let event = &news["events"][0];
    assert_eq!(
        (&event["data"]["thread"], &event["data"]["outcome"]),
        (&json!(id), &json!("completed"))
    );
    assert!(news["truncated"] == false && event["eventId"].as_str().unwrap().starts_with("evt_"));
    let none = poll(&rig, &token, "thread.run_settled", &news["cursor"]);
    assert_eq!(none["events"], json!([]));
    assert_eq!(
        poll(&rig, &token, "thread.run_settled", &json!("old.4"))["truncated"],
        true
    );
}

#[test]
fn a_question_is_told_and_so_is_its_answer() {
    let rig = rig();
    let token = enter(&rig, "read");
    let asks = poll(&rig, &token, "thread.needs_input", &Value::Null)["cursor"].clone();
    let id = rig.start(&rig.project(false), false).id;
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    rig.emit(
        &id,
        json!({"event": "approval_request", "id": "7", "tool": "ls", "options": []}),
    );
    let news = |name: &str| {
        until(name, || {
            let news = poll(&rig, &token, name, &asks);
            news["events"].get(0).map(|e| e["data"].clone())
        })
    };
    let asked = news("thread.needs_input");
    assert_eq!(asked["thread"], json!(id));
    rig.emit(
        &id,
        json!({"event": "reply", "text": "Done", "stop_reason": "cancelled"}),
    );
    assert_eq!(news("thread.input_resolved")["request"], asked["request"]);
    assert_eq!(news("thread.run_settled")["outcome"], "stopped");
}

#[test]
fn a_question_to_the_service_must_be_a_right_one() {
    let rig = rig();
    let token = enter(&rig, "read");
    let code = |name: &str, more: Value| {
        let mut asked = json!({"name": name});
        asked.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        say(&rig, &token, "events/subscribe", &asked)["error"]["code"].clone()
    };
    let to = |url: &str, secret: &str| json!({"delivery": {"url": url, "secret": secret}});
    assert_eq!(code("thread.none", json!({})), -32023);
    for bad in [
        json!({}),
        to("https://1.1.1.1/a", "short"),
        to("http://1.1.1.1/a", FIRST),
        to("https://127.0.0.1/a", FIRST),
        json!({"arguments": {"thread": "x"}}),
    ] {
        assert_eq!(code("pr.watch_wake", bad.clone()), -32602, "{bad}");
    }
    let line = json!({"delivery": {"mode": "line", "url": "https://1.1.1.1/a"}});
    assert_eq!(code("pr.watch_wake", line), -32026);
    let bare = json!({"jsonrpc": "2.0", "id": 1, "method": "events/poll", "params": {"name": "pr.watch_wake"}});
    let send = |body: &Value| {
        let call = Client::new().post(format!("{}/mcp", rig.url)).bearer_auth(&token);
        let answer = call.json(body).send().unwrap();
        (
            answer.status().as_u16(),
            answer.json::<Value>().unwrap()["error"]["code"].clone(),
        )
    };
    assert_eq!(send(&bare), (400, json!(-32020)));
    let old = json!({"io.modelcontextprotocol/protocolVersion": "1999-01-01"});
    let old = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {"_meta": old}});
    assert_eq!(send(&old), (400, json!(-32022)));
}

#[test]
fn an_open_line_tells_what_happens_until_the_app_is_removed() {
    let rig = rig();
    let token = enter(&rig, "read");
    let asked = json!({"name": "thread.run_settled", "heartbeatMs": 1});
    let mut lines = Lines(BufReader::new(open(&rig, &token, "events/stream", &asked)));
    let first = lines.next().unwrap();
    assert_eq!(first["method"], "notifications/events/active");
    assert_eq!(first["params"]["heartbeatMs"], 1_000);
    assert_eq!(first["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"], 7);
    let id = worked(&rig);
    let mut next = |what: &str| loop {
        let line = lines.next().unwrap();
        if line["method"] == format!("notifications/events/{what}") {
            return line["params"].clone();
        }
    };
    let event = next("event");
    assert_eq!(event["data"]["thread"], json!(id));
    assert_eq!(next("heartbeat")["cursor"], event["cursor"]);
    let app = rig.hub.outsiders()[0].id.clone();
    rig.act("outside.remove", &[("id", &app)]).unwrap();
    assert_eq!(next("terminated")["error"]["code"], -32024);
    assert_eq!(lines.next().unwrap()["result"]["resultType"], "complete");
    assert!(lines.next().is_none());
}

#[test]
fn a_named_address_is_called_with_a_signature_and_again_when_it_fails() {
    let rig = rig();
    let token = enter(&rig, "read");
    let receiver = Receiver::new(true, vec![503]);
    rig.act("outside.near", &[("host", "127.0.0.1")]).unwrap();
    let subscribe = |secret: &str| say(&rig, &token, "events/subscribe", &receiver.wish(secret))["result"].clone();
    let made = subscribe(FIRST);
    assert!(
        made["refreshBefore"].is_string() && made["deliveryStatus"].is_null(),
        "{made}"
    );
    let id = worked(&rig);
    let calls = receiver.wait(3);
    assert_eq!(calls[0].body["type"], "verification");
    assert!(calls[0].head("webhook-id").starts_with("msg_verification_"));
    assert_eq!(calls[1].body, calls[2].body);
    assert_eq!(calls[1].head("webhook-id"), calls[2].head("webhook-id"));
    let last = &calls[2];
    assert_eq!(last.body["data"]["thread"], json!(id));
    assert_eq!(last.head("x-mcp-subscription-id"), made["id"].as_str().unwrap());
    assert_eq!(last.head("webhook-signature").split(' ').count(), 1);
    assert!(
        rows(&rig.page("outside"))
            .iter()
            .any(|r| r.about.contains("1 web hook"))
    );

    let again = until("a good call", || {
        let again = subscribe(SECOND);
        again["deliveryStatus"]["lastDeliveryAt"].is_string().then_some(again)
    });
    assert!(again["id"] == made["id"] && again["deliveryStatus"]["lastError"].is_null());
    rig.finish(&id, "And the tests", "Tested");
    let calls = receiver.wait(4);
    assert_eq!(calls[3].head("webhook-signature").split(' ').count(), 2);

    let stop = || say(&rig, &token, "events/unsubscribe", &receiver.wish(""));
    assert_eq!(stop()["result"]["resultType"], "complete");
    assert_eq!(stop()["error"]["data"]["kind"], "subscription");
}

#[test]
fn an_address_that_did_not_agree_is_not_called_and_a_removed_app_ends_its_calls() {
    let rig = rig();
    let token = enter(&rig, "read");
    rig.act("outside.near", &[("host", "127.0.0.1")]).unwrap();
    let mute = Receiver::new(false, Vec::new());
    for _ in 0..2 {
        let refused = say(&rig, &token, "events/subscribe", &mute.wish(FIRST))["error"].clone();
        let why = (refused["code"].clone(), refused["data"]["reason"].clone());
        assert_eq!(why, (json!(-32027), json!("challenge_failed")));
    }
    assert_eq!(mute.wait(1).len(), 1);
    let good = Receiver::new(true, Vec::new());
    assert!(say(&rig, &token, "events/subscribe", &good.wish(FIRST))["result"]["id"].is_string());
    let app = rig.hub.outsiders()[0].id.clone();
    rig.act("outside.remove", &[("id", &app)]).unwrap();
    worked(&rig);
    let calls = good.wait(2);
    assert_eq!((&calls[1].body["type"], calls.len()), (&json!("terminated"), 2));
}

#[test]
fn a_host_is_named_without_its_address_around_it() {
    let rig = rig();
    for bad in ["https://a.example.com", "a.example.com/x", "a.example.com:80", "a@b"] {
        assert!(rig.act("outside.near", &[("host", bad)]).is_err(), "{bad}");
    }
    rig.act("outside.near", &[("host", "Hooks.example.ts.net")]).unwrap();
    let shown = |rig: &Rig| {
        rows(&rig.page("outside"))
            .iter()
            .any(|r| r.title == "hooks.example.ts.net")
    };
    assert!(shown(&rig));
    rig.act("outside.far", &[("host", "hooks.example.ts.net")]).unwrap();
    assert!(!shown(&rig));
}
