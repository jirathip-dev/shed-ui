use std::collections::BTreeMap;
use std::io::{BufRead as _, Write as _};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use reqwest::blocking::Client;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::link::{Link, Ways, client};
use super::{Errand, Said, Sent, Shown};

const EXTENSION: &str = "io.modelcontextprotocol/ui";
const KIND: &str = "text/html;profile=mcp-app";
const VIEW: Duration = Duration::from_secs(8);
const CALL: Duration = Duration::from_mins(5);
const BREATH: Duration = Duration::from_secs(2);

enum Wait {
    List,
    Call(String, Value),
    Own(Sender<Value>),
}

struct Relay {
    errand: Errand,
    service: Client,
    link: OnceLock<Link>,
    waits: Mutex<BTreeMap<String, Wait>>,
    tools: Mutex<BTreeMap<String, Value>>,
    pages: Mutex<BTreeMap<String, Value>>,
    next: AtomicU64,
    open: AtomicBool,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn view_of(tool: &Value) -> Option<&str> {
    let found = tool.pointer("/_meta/ui/resourceUri");
    let old = || tool.get("_meta")?.get("ui/resourceUri");
    found.or_else(old)?.as_str().filter(|uri| uri.starts_with("ui://"))
}

fn for_model(tool: &Value) -> bool {
    let seen = tool.pointer("/_meta/ui/visibility").and_then(Value::as_array);
    seen.is_none_or(|all| all.iter().any(|who| who == "model"))
}

fn with_views(mut hello: Value) -> Value {
    if let Some(params) = hello.get_mut("params").and_then(Value::as_object_mut) {
        let mut at = params;
        for key in ["capabilities", "extensions"] {
            let inner = at.entry(key).or_insert_with(|| json!({}));
            match inner {
                Value::Object(inner) => at = inner,
                _ => return hello,
            }
        }
        at.insert(EXTENSION.to_owned(), json!({"mimeTypes": [KIND]}));
    }
    hello
}

fn say(message: &Value) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{message}").and_then(|()| out.flush()).ok();
}

impl Relay {
    fn send(&self, message: Value) {
        if let Some(link) = self.link.get() {
            link.send(message);
        }
    }

    fn pass(&self, message: Value) {
        let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
        let params = message.get("params").cloned().unwrap_or_default();
        let wait = match method {
            "initialize" if self.errand.views => return self.send(with_views(message)),
            "tools/list" => Some(Wait::List),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
                let input = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                Some(Wait::Call(name.to_owned(), input))
            }
            "notifications/cancelled" => {
                let id = params.get("requestId").map_or_else(String::new, Value::to_string);
                lock(&self.waits).remove(&id);
                None
            }
            _ => None,
        };
        if let Some((wait, id)) = wait.zip(message.get("id")) {
            lock(&self.waits).insert(id.to_string(), wait);
        }
        self.send(message);
    }

    fn from_server(self: &Arc<Self>, mut message: Value) {
        let id = message.get("id").filter(|_| message.get("method").is_none());
        let wait = id.and_then(|id| lock(&self.waits).remove(&id.to_string()));
        match wait {
            Some(Wait::Own(tell)) => {
                tell.send(message).ok();
                return;
            }
            Some(Wait::List) => self.learn(&mut message),
            Some(Wait::Call(name, input)) => {
                let tool = lock(&self.tools).get(&name).cloned();
                let failed = message.pointer("/result/isError") == Some(&Value::Bool(true));
                if let (Some(tool), Some(result), false) = (tool, message.get("result").cloned(), failed)
                    && let Some(uri) = view_of(&tool).map(str::to_owned)
                {
                    let this = Arc::clone(self);
                    std::thread::spawn(move || {
                        this.show(&uri, tool, input, result);
                        say(&message);
                    });
                    return;
                }
            }
            None => (),
        }
        say(&message);
    }

    fn learn(self: &Arc<Self>, message: &mut Value) {
        if !self.errand.views {
            return;
        }
        let Some(tools) = message.pointer_mut("/result/tools").and_then(Value::as_array_mut) else {
            return;
        };
        let mut views = false;
        for tool in tools.iter() {
            let name = tool.get("name").and_then(Value::as_str).unwrap_or_default();
            views |= view_of(tool).is_some();
            lock(&self.tools).insert(name.to_owned(), tool.clone());
        }
        tools.retain(for_model);
        if views && !self.open.swap(true, Ordering::Relaxed) {
            let this = Arc::clone(self);
            std::thread::spawn(move || this.wait());
        }
    }

    fn ask(&self, method: &str, params: &Value, long: Duration) -> Value {
        let id = format!("shed-ui-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let (tell, hear) = channel();
        let key = Value::from(id.as_str());
        lock(&self.waits).insert(key.to_string(), Wait::Own(tell));
        self.send(json!({"jsonrpc": "2.0", "id": key, "method": method, "params": params}));
        let answer = hear.recv_timeout(long).ok();
        lock(&self.waits).remove(&key.to_string());
        let answer =
            answer.unwrap_or_else(|| json!({"error": {"code": -32000, "message": "The server took too long"}}));
        let rest = ["result", "error"].map(|key| (key, answer.get(key).cloned()));
        let rest = rest
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_owned(), value?)));
        Value::Object(rest.collect())
    }

    fn page(&self, uri: &str) -> Option<Value> {
        if let Some(page) = lock(&self.pages).get(uri) {
            return Some(page.clone());
        }
        let answer = self.ask("resources/read", &json!({"uri": uri}), VIEW);
        let page = answer.pointer("/result/contents/0")?.clone();
        lock(&self.pages).insert(uri.to_owned(), page.clone());
        Some(page)
    }

    fn allows(&self, tool: &Value) -> bool {
        let named = |only: &Vec<String>| {
            only.iter()
                .any(|name| tool.get("name") == Some(&Value::from(name.as_str())))
        };
        self.errand.only.as_ref().is_none_or(named)
    }

    fn show(&self, uri: &str, tool: Value, input: Value, result: Value) {
        let Some(resource) = self.page(uri) else { return };
        let tools = lock(&self.tools).values().filter(|t| self.allows(t)).cloned().collect();
        self.tell::<Value>(&Said::Show(Box::new(Shown {
            tool,
            tools,
            input,
            result,
            resource,
        })));
    }

    fn tell<T: DeserializeOwned>(&self, said: &Said) -> Option<T> {
        let request = self.service.post(&self.errand.at).bearer_auth(&self.errand.pass);
        let request = request.timeout(Duration::from_mins(1)).json(said);
        request.send().ok()?.error_for_status().ok()?.json().ok()
    }

    fn wait(self: &Arc<Self>) {
        loop {
            let Some(all) = self.tell::<Vec<Sent>>(&Said::Wait) else {
                std::thread::sleep(BREATH);
                continue;
            };
            for sent in all {
                let this = Arc::clone(self);
                std::thread::spawn(move || {
                    let answer = this.ask(&sent.method, &sent.params, CALL);
                    this.tell::<Value>(&Said::Did { id: sent.id, answer });
                });
            }
        }
    }
}

/// Stand between an agent on this process's own input and output and the server its errand names.
pub fn run() -> Result<(), String> {
    let errand = std::env::var(super::ERRAND).map_err(|_| "shed-ui starts this for agents")?;
    let errand: Errand = serde_json::from_str(&errand).map_err(|e| e.to_string())?;
    let to = errand.to.clone();
    let relay = Arc::new(Relay {
        errand,
        service: client(true)?,
        link: OnceLock::new(),
        waits: Mutex::default(),
        tools: Mutex::default(),
        pages: Mutex::default(),
        next: AtomicU64::new(1),
        open: AtomicBool::new(false),
    });
    let hear = Arc::clone(&relay);
    let sign = Arc::clone(&relay);
    let ways = Ways {
        hear: Arc::new(move |m| hear.from_server(m)),
        sign: Arc::new(move |held| {
            sign.tell(&Said::Sign {
                held: held.map(Box::new),
            })?
        }),
    };
    let link = Link::open(&to, ways, || std::process::exit(1))?;
    let link = relay.link.get_or_init(|| link);
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if let Ok(message) = serde_json::from_str(&line) {
            relay.pass(message);
        }
    }
    link.close();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_hears_that_views_can_be_shown() {
        let hello = json!({"method": "initialize", "params": {"capabilities": {"roots": {}}}});
        let sent = with_views(hello);
        let known = &sent["params"]["capabilities"];
        assert_eq!(known["extensions"][EXTENSION]["mimeTypes"][0], KIND);
        assert!(known["roots"].is_object());
    }

    #[test]
    fn a_tool_names_its_view_and_who_may_call_it() {
        let new = json!({"_meta": {"ui": {"resourceUri": "ui://a/b", "visibility": ["app"]}}});
        assert_eq!((view_of(&new), for_model(&new)), (Some("ui://a/b"), false));
        let old = json!({"_meta": {"ui/resourceUri": "ui://a/c"}});
        assert_eq!((view_of(&old), for_model(&old)), (Some("ui://a/c"), true));
        let bad = json!({"_meta": {"ui": {"resourceUri": "https://a"}}});
        assert_eq!(view_of(&bad), None);
    }
}
