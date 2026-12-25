use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::blocking::{Client, Response};
use reqwest::redirect::Policy;
use serde_json::{Value, json};

use super::To;
use crate::oauth::{Grant, HEADER};

const SESSION: &str = "mcp-session-id";

/// What takes the messages a server sends.
pub type Hear = Arc<dyn Fn(Value) + Send + Sync>;

/// What gets a newer sign-in for the one a server refused.
pub type Sign = Arc<dyn Fn(Option<Grant>) -> Option<Grant> + Send + Sync>;

pub struct Ways {
    pub hear: Hear,
    pub sign: Sign,
}

/// The way to a server.
pub enum Link {
    Run(Mutex<Option<ChildStdin>>, Mutex<Child>),
    Web(Arc<Web>),
}

pub struct Web {
    client: Client,
    url: String,
    headers: BTreeMap<String, String>,
    now: Mutex<Now>,
    hear: Hear,
    sign: Option<Sign>,
    grant: Mutex<Option<Grant>>,
}

#[derive(Default)]
struct Now {
    session: Option<String>,
    version: Option<String>,
    hello: Option<Value>,
}

/// A web client that never takes headers to another site.
pub fn client(local: bool) -> Result<Client, String> {
    let near = Policy::custom(|attempt| {
        let first = attempt.previous().first();
        if attempt.previous().len() < 5 && first.is_some_and(|f| f.origin() == attempt.url().origin()) {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    let made = Client::builder()
        .user_agent("shed-ui")
        .connect_timeout(Duration::from_secs(20))
        .timeout(None)
        .redirect(near);
    let made = if local { made.no_proxy() } else { made };
    made.build().map_err(|e| e.to_string())
}

fn refusal(id: &Value, why: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": why}})
}

impl Link {
    /// Start the server, or get ready to call it. `ways.hear` gets what it sends, `ended` runs when it is gone.
    pub fn open(to: &To, ways: Ways, ended: impl FnOnce() + Send + 'static) -> Result<Self, String> {
        let (command, args) = match to {
            To::Run { command, args } => (command, args),
            To::Web { url, headers, signs } => {
                let value = |(header, name): (&String, &String)| Some((header.clone(), std::env::var(name).ok()?));
                let mut headers: BTreeMap<String, String> = headers.iter().filter_map(value).collect();
                let grant = signs.then(|| headers.remove(HEADER)).flatten();
                return Ok(Self::Web(Arc::new(Web {
                    client: client(false)?,
                    url: url.clone(),
                    headers,
                    now: Mutex::default(),
                    hear: ways.hear,
                    sign: signs.then_some(ways.sign),
                    grant: Mutex::new(grant.and_then(|g| serde_json::from_str(&g).ok())),
                })));
            }
        };
        let mut child = Command::new(command)
            .args(args)
            .env_remove(super::ERRAND)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{command}: {e}"))?;
        let (input, output) = (child.stdin.take(), child.stdout.take());
        std::thread::spawn(move || {
            for line in output
                .into_iter()
                .flat_map(|o| BufReader::new(o).lines())
                .map_while(Result::ok)
            {
                if let Ok(message) = serde_json::from_str(&line) {
                    (ways.hear)(message);
                }
            }
            ended();
        });
        Ok(Self::Run(Mutex::new(input), Mutex::new(child)))
    }

    /// Send a message. Answers come to `hear`, also when the server cannot be reached.
    pub fn send(&self, message: Value) {
        match self {
            Self::Run(input, _) => {
                let mut input = input.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(input) = input.as_mut() {
                    writeln!(input, "{message}").and_then(|()| input.flush()).ok();
                }
            }
            Self::Web(web) => {
                let web = Arc::clone(web);
                if message.get("id").is_some() && message.get("method").is_some() {
                    std::thread::spawn(move || web.request(&message));
                } else {
                    web.post(&message).ok();
                    if message.get("method").and_then(Value::as_str) == Some("notifications/initialized") {
                        std::thread::spawn(move || web.listen());
                    }
                }
            }
        }
    }

    /// Let go of the server.
    pub fn close(&self) {
        match self {
            Self::Run(input, child) => {
                drop(input.lock().unwrap_or_else(PoisonError::into_inner).take());
                let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
                child.kill().ok();
                child.wait().ok();
            }
            Self::Web(web) => web.leave(),
        }
    }
}

impl Web {
    fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn signed(&self, mut request: reqwest::blocking::RequestBuilder) -> reqwest::blocking::RequestBuilder {
        for (name, value) in &self.headers {
            request = request.header(name, value);
        }
        if let Some(grant) = &*self.grant() {
            request = request.bearer_auth(&grant.token);
        }
        let now = self.now();
        if let Some(session) = &now.session {
            request = request.header(SESSION, session);
        }
        if let Some(version) = &now.version {
            request = request.header("mcp-protocol-version", version);
        }
        request
    }

    fn grant(&self) -> std::sync::MutexGuard<'_, Option<Grant>> {
        self.grant.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn renew(&self) -> bool {
        let Some(sign) = &self.sign else { return false };
        let held = self.grant().clone();
        let new = sign(held);
        let found = new.is_some();
        if found {
            *self.grant() = new;
        }
        found
    }

    fn asked(&self, ask: impl Fn() -> Result<Response, String>) -> Result<Response, String> {
        if self.grant().as_ref().is_some_and(Grant::old) {
            self.renew();
        }
        let answer = ask()?;
        if answer.status() == StatusCode::UNAUTHORIZED && self.renew() {
            return ask();
        }
        Ok(answer)
    }

    fn post(&self, message: &Value) -> Result<Response, String> {
        self.asked(|| self.post_once(message))
    }

    fn post_once(&self, message: &Value) -> Result<Response, String> {
        let request = self
            .client
            .post(&self.url)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .body(message.to_string());
        let answer = self.signed(request).send();
        answer.map_err(|e| format!("The server cannot be reached: {}", e.without_url()))
    }

    fn request(&self, message: &Value) {
        let id = message.get("id").unwrap_or(&Value::Null);
        let hello = message.get("method").and_then(Value::as_str) == Some("initialize");
        if hello {
            *self.now() = Now {
                hello: Some(message.clone()),
                ..Now::default()
            };
        }
        let mut answer = self.post(message);
        let lost = matches!(&answer, Ok(a) if a.status() == StatusCode::NOT_FOUND) && self.now().session.is_some();
        if lost && !hello && self.again() {
            answer = self.post(message);
        }
        let heard = answer.and_then(|answer| {
            if answer.status() == StatusCode::UNAUTHORIZED && self.sign.is_some() {
                return Err("The person has to sign in to this server first. They were asked in shed-ui".to_owned());
            }
            if !answer.status().is_success() {
                return Err(format!("The server answered {}", answer.status().as_u16()));
            }
            self.keep(&answer, hello);
            let mut answered = false;
            read(answer, |message| {
                answered |= message.get("id") == Some(id) && message.get("method").is_none();
                if hello && let Some(version) = message.pointer("/result/protocolVersion").and_then(Value::as_str) {
                    self.now().version = Some(version.to_owned());
                }
                (self.hear)(message);
            });
            answered
                .then_some(())
                .ok_or_else(|| "The server gave no answer".to_owned())
        });
        if let Err(why) = heard {
            (self.hear)(refusal(id, &why));
        }
    }

    fn keep(&self, answer: &Response, hello: bool) {
        let session = answer.headers().get(SESSION).and_then(|v| v.to_str().ok());
        if let Some(session) = session.filter(|_| hello) {
            self.now().session = Some(session.to_owned());
        }
    }

    fn again(&self) -> bool {
        let Some(hello) = self.now().hello.clone() else {
            return false;
        };
        self.now().session = None;
        let Ok(answer) = self.post(&hello) else { return false };
        self.keep(&answer, true);
        read(answer, |_| ());
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        self.post(&ready).is_ok_and(|a| a.status().is_success())
    }

    fn listen(&self) {
        let ask = || {
            let request = self.client.get(&self.url).header("accept", "text/event-stream");
            self.signed(request).send().map_err(|e| e.to_string())
        };
        if let Ok(answer) = self.asked(ask)
            && answer.status() == StatusCode::OK
        {
            read(answer, |message| (self.hear)(message));
        }
    }

    fn leave(&self) {
        if self.now().session.is_some() {
            let request = self.client.delete(&self.url).timeout(Duration::from_secs(2));
            self.signed(request).send().ok();
        }
    }
}

fn read(answer: Response, mut each: impl FnMut(Value)) {
    let kind = answer.headers().get("content-type").and_then(|v| v.to_str().ok());
    if !kind.is_some_and(|k| k.starts_with("text/event-stream")) {
        let whole = answer.text().ok().and_then(|t| serde_json::from_str(&t).ok());
        match whole {
            Some(Value::Array(all)) => all.into_iter().for_each(each),
            Some(one) => each(one),
            None => (),
        }
        return;
    }
    let mut data = String::new();
    for line in BufReader::new(answer).lines().map_while(Result::ok) {
        if let Some(more) = line.strip_prefix("data:") {
            data.push_str(more);
            data.push('\n');
        } else if line.is_empty()
            && let Ok(message) = serde_json::from_str(&std::mem::take(&mut data))
        {
            each(message);
        }
    }
}
