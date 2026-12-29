mod disk;
mod error;
mod kept;
mod letter;
mod line;
mod notice;
mod outbox;
mod tunnel;
mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::StreamExt as _;
use reqwest::{Client, RequestBuilder, StatusCode, Url};
use serde::de::DeserializeOwned;
use shed_ui_core::call::{APP, PairRequest, Paired};
use shed_ui_core::store::Asked;
use shed_ui_core::{Arg, Command, Event, PageCall, Reply, Snapshot, Store, TerminalCall, ThreadCall};
use tokio::runtime::Runtime;
use tokio::sync::Notify;

pub use error::Error;
use kept::Kept;
pub use letter::{Letter, Packed};

const QUIET_LIMIT: Duration = Duration::from_secs(40);
const RETRY: Duration = Duration::from_secs(2);

/// How the connection stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Connecting,
    Online,
    Offline,
    Unpaired,
}

struct Shared {
    http: Client,
    url: Url,
    token: String,
    store: Mutex<Store>,
    link: Mutex<Link>,
    open: Mutex<BTreeSet<String>>,
    app: String,
    eyes: watch::Eyes,
    gaps: AtomicU64,
    heard: AtomicU64,
    tunnels: Mutex<BTreeMap<u16, u16>>,
    notice: Mutex<notice::Notice>,
    kept: Mutex<Kept>,
    wake: Notify,
    changed: Box<dyn Fn() + Send + Sync>,
}

/// One client's connection. Dropping it ends it.
pub struct Session {
    shared: Arc<Shared>,
    runtime: Option<Runtime>,
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

fn address(url: &str) -> Result<Url, Error> {
    let url = url.trim().trim_end_matches('/');
    let full = if url.contains("://") {
        url.to_owned()
    } else {
        format!("https://{url}")
    };
    let bad = || Error::Refused("That is not a service address".into());
    let url = Url::parse(&full).map_err(|_| bad())?;
    let host = url.host_str().ok_or_else(bad)?;
    let local = matches!(host, "127.0.0.1" | "localhost" | "[::1]");
    if url.scheme() == "https" || (url.scheme() == "http" && local) {
        Ok(url)
    } else {
        Err(Error::Refused("Use the https:// address of the service".into()))
    }
}

fn http() -> Result<Client, Error> {
    Ok(Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

async fn reach(request: RequestBuilder) -> Result<reqwest::Response, Error> {
    let response = request.send().await?;
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED {
        return Err(Error::Unpaired);
    }
    if !status.is_success() {
        let why = error::said(status, &response.text().await.unwrap_or_default());
        return Err(if status.is_server_error() {
            Error::Unsure(why)
        } else {
            Error::Refused(why)
        });
    }
    Ok(response)
}

const fn nobody_heard<T>(done: &Result<T, Error>) -> bool {
    matches!(done, Err(Error::Offline(_)))
}

const fn place(command: &Command) -> Option<&String> {
    match command {
        Command::Terminal(TerminalCall::Open { thread } | TerminalCall::Run { thread, .. }) => Some(thread),
        _ => None,
    }
}

fn nothing() -> Command {
    let nothing = ThreadCall::Send {
        thread: String::new(),
        text: String::new(),
        files: Vec::new(),
        now: false,
    };
    nothing.into()
}

async fn answer<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, Error> {
    Ok(reach(request).await?.json().await?)
}

fn runtime() -> Result<Runtime, Error> {
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    builder
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| Error::Offline(e.to_string()))
}

/// Trade a pairing code for this device's own token.
pub fn pair(url: &str, code: &str, name: &str) -> Result<Paired, Error> {
    let url = format!("{}api/v1/pair", address(url)?);
    let ask = PairRequest {
        code: code.trim().to_owned(),
        name: name.to_owned(),
    };
    runtime()?.block_on(async { answer(http()?.post(url).json(&ask).timeout(Duration::from_secs(20))).await })
}

impl Session {
    /// Connect and stay connected; `changed` runs whenever the store or the link did.
    pub fn open(url: &str, token: &str, changed: impl Fn() + Send + Sync + 'static) -> Result<Self, Error> {
        Self::begin(url, token, Kept::default(), Snapshot::default(), changed)
    }

    fn begin(
        url: &str,
        token: &str,
        kept: Kept,
        snapshot: Snapshot,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        let mut store = Store::default();
        store.snapshot = snapshot;
        let shared = Arc::new(Shared {
            http: http()?,
            url: address(url)?,
            token: token.to_owned(),
            store: Mutex::new(store),
            kept: Mutex::new(kept),
            link: Mutex::default(),
            open: Mutex::default(),
            app: outbox::new_id(),
            eyes: watch::Eyes::default(),
            gaps: AtomicU64::new(0),
            heard: AtomicU64::new(0),
            tunnels: Mutex::default(),
            notice: Mutex::default(),
            wake: Notify::new(),
            changed: Box::new(changed),
        });
        let runtime = runtime()?;
        runtime.spawn(Arc::clone(&shared).run());
        runtime.spawn(Arc::clone(&shared).tell());
        Ok(Self {
            shared,
            runtime: Some(runtime),
        })
    }

    pub fn store(&self) -> MutexGuard<'_, Store> {
        lock(&self.shared.store)
    }

    pub fn link(&self) -> Link {
        lock(&self.shared.link).clone()
    }

    /// Try again now, such as when the app comes back to the front.
    pub fn retry(&self) {
        self.shared.wake.notify_one();
    }

    /// Ask the service for something and wait for its answer. Never call this on a UI thread.
    pub fn call(&self, command: impl Into<Command>) -> Result<Reply, Error> {
        let command = command.into();
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        runtime.block_on(Arc::clone(&self.shared).perform(command))
    }

    /// [`Session::call`] under a name of its own. Asked for twice, it is done once.
    pub fn call_as(&self, once: &str, command: impl Into<Command>) -> Result<Reply, Error> {
        let command = command.into();
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        let asked = lock(&self.shared.store).asks();
        let reply = runtime.block_on(self.shared.call_once(&command, Some(once)))?;
        if self.shared.take(&command, &reply, asked) {
            (self.shared.changed)();
        }
        Ok(reply)
    }

    /// Whether the message that was sent under this name arrived. When it did not, it never will.
    pub fn arrived(&self, once: &str) -> Result<bool, Error> {
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        let arrived = runtime.block_on(self.shared.arrived(once))?;
        (self.shared.changed)();
        Ok(arrived)
    }

    /// Take in what another session of the same app was answered, asked for at `asked` in this one's store.
    pub fn learn(&self, reply: &Reply, asked: Asked) {
        if self.shared.take(&nothing(), reply, asked) {
            (self.shared.changed)();
        }
    }

    /// [`Session::call`] for callers that can await it, on any runtime.
    pub async fn ask(&self, command: Command) -> Result<Reply, Error> {
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        let work = runtime.spawn(Arc::clone(&self.shared).perform(command));
        work.await.map_err(|e| Error::Offline(e.to_string()))?
    }

    /// Send a file for a prompt to take along. Returns what the prompt names it by.
    pub async fn upload(&self, name: &str, bytes: Vec<u8>) -> Result<String, Error> {
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        let (shared, name) = (Arc::clone(&self.shared), name.to_owned());
        let work = runtime.spawn(async move { shared.upload(&name, bytes).await });
        work.await.map_err(|e| Error::Offline(e.to_string()))?
    }

    /// The bytes of a sent file.
    pub async fn download(&self, upload: &str) -> Result<Vec<u8>, Error> {
        self.bytes("upload", upload.split('/')).await
    }

    /// The bytes of a file in a thread's folder.
    pub async fn file(&self, thread: &str, path: &str) -> Result<Vec<u8>, Error> {
        self.bytes("file", std::iter::once(thread).chain(path.split('/'))).await
    }

    /// The next picture of a glass that differs from the one with `mark`, or nothing when it stays the same.
    pub async fn glass(&self, id: &str, mark: &str) -> Result<Option<Sight>, Error> {
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        let asked = self.shared.http.get(self.shared.at(&format!("glass/{id}")));
        let request = asked.header("x-mark", mark).bearer_auth(&self.shared.token);
        let work = runtime.spawn(async move {
            let answer = reach(request).await?;
            let mark = answer.headers().get("x-mark").and_then(|m| m.to_str().ok());
            let Some(mark) = mark.map(str::to_owned) else {
                return Ok(None);
            };
            let bytes = answer.bytes().await?.to_vec();
            Ok(Some(Sight { mark, bytes }))
        });
        work.await.map_err(|e| Error::Offline(e.to_string()))?
    }

    async fn bytes(&self, route: &str, names: impl Iterator<Item = &str>) -> Result<Vec<u8>, Error> {
        let Some(runtime) = &self.runtime else {
            return Err(Error::Offline(String::new()));
        };
        let mut url = Url::parse(&self.shared.at(route)).map_err(|_| Error::Offline(String::new()))?;
        if let Ok(mut parts) = url.path_segments_mut() {
            parts.extend(names);
        }
        let request = self.shared.http.get(url).bearer_auth(&self.shared.token);
        let work = runtime.spawn(async move { Ok(reach(request).await?.bytes().await?.to_vec()) });
        work.await.map_err(|e| Error::Offline(e.to_string()))?
    }

    /// Say that the person has this text in the composer of a thread, on every change of it. The control thread hears no news meanwhile.
    pub fn writes(&self, thread: &str, text: &str) {
        let charge = {
            let store = self.store();
            if !store.holds_news(thread, text) {
                return;
            }
            store.charges()
        };
        let (Some(runtime), Some(told)) = (
            &self.runtime,
            lock(&self.shared.notice).due(thread, charge, outbox::passed()),
        ) else {
            return;
        };
        let (shared, thread) = (Arc::clone(&self.shared), thread.to_owned());
        runtime.spawn(async move {
            let act = "control.writing".to_owned();
            let args = vec![Arg {
                key: "thread".to_owned(),
                value: thread.clone(),
            }];
            let done = shared.call(&PageCall::Act { act, args }.into()).await;
            if nobody_heard(&done) {
                lock(&shared.notice).lost(&thread, told, outbox::passed());
            }
        });
    }

    /// Stop keeping a thread's timeline.
    pub fn close(&self, thread: &str) {
        lock(&self.shared.open).remove(thread);
        let detail = self.store().details.remove(thread);
        if let Some(detail) = detail {
            lock(&self.shared.kept).hold(&detail);
        }
    }
}

/// A picture of a live glass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sight {
    /// Names this picture when asking for the next one.
    pub mark: String,
    pub bytes: Vec<u8>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

impl Shared {
    fn at(&self, path: &str) -> String {
        format!("{}api/v1/{path}", self.url)
    }

    async fn perform(self: Arc<Self>, command: Command) -> Result<Reply, Error> {
        let mut seen = false;
        if let Command::Thread(ThreadCall::Open { thread }) = &command {
            lock(&self.open).insert(thread.clone());
            seen = self.recall(thread);
        }
        if seen {
            (self.changed)();
        }
        let mut gaps = self.gaps.load(Ordering::SeqCst);
        let (reply, asked) = match self.ask(&command).await {
            Err(Error::Offline(_)) if seen => return Ok(Reply::Done),
            reply => reply?,
        };
        if let Reply::Terminal { terminal } = &reply {
            while gaps != self.gaps.load(Ordering::SeqCst) {
                gaps = self.gaps.load(Ordering::SeqCst);
                let terminal = terminal.clone();
                self.call(&TerminalCall::Scrollback { terminal }.into()).await?;
            }
            if lock(&self.store).ended(terminal) {
                return Err(Error::Refused("That terminal is closed".into()));
            }
        }
        if self.take(&command, &reply, asked) {
            (self.changed)();
        }
        Ok(reply)
    }

    async fn ask(&self, command: &Command) -> Result<(Reply, Asked), Error> {
        loop {
            let asked = lock(&self.store).asks();
            let reply = self.call(command).await?;
            match &reply {
                Reply::Detail { detail } if !lock(&self.store).open((**detail).clone(), asked) => {}
                _ => return Ok((reply, asked)),
            }
        }
    }

    fn asking(&self, command: &Command) -> RequestBuilder {
        let request = self.http.post(self.at("call")).bearer_auth(&self.token);
        request.header(APP, &self.app).json(command)
    }

    async fn call(&self, command: &Command) -> Result<Reply, Error> {
        self.call_once(command, None).await
    }

    async fn call_once(&self, command: &Command, once: Option<&str>) -> Result<Reply, Error> {
        let mut request = self.asking(command);
        if let Some(once) = once {
            request = request.header("x-once", once);
        }
        answer(request.timeout(Duration::from_mins(3))).await
    }

    async fn arrived(&self, once: &str) -> Result<bool, Error> {
        let (nothing, asked) = (nothing(), lock(&self.store).asks());
        match self.call_once(&nothing, Some(once)).await {
            Ok(reply) => {
                self.take(&nothing, &reply, asked);
                Ok(true)
            }
            Err(Error::Refused(_)) => Ok(false),
            Err(why) => Err(why),
        }
    }

    async fn upload(&self, name: &str, bytes: Vec<u8>) -> Result<String, Error> {
        let mut url = Url::parse(&self.at("upload")).map_err(|_| Error::Offline(String::new()))?;
        if let Ok(mut parts) = url.path_segments_mut() {
            parts.push(name);
        }
        let request = self.http.post(url).bearer_auth(&self.token).body(bytes);
        match answer(request.timeout(Duration::from_mins(5))).await? {
            Reply::Text { text } => Ok(text),
            _ => Err(Error::Refused("The upload went nowhere".into())),
        }
    }

    fn take(&self, command: &Command, reply: &Reply, asked: Asked) -> bool {
        let mut store = lock(&self.store);
        match reply {
            Reply::Detail { .. } => {}
            Reply::Thread { thread } => {
                let thread = thread.clone();
                store.answered(Event::Thread { thread }, asked);
            }
            Reply::Project { project } => {
                let project = project.clone();
                store.answered(Event::Project { project }, asked);
            }
            Reply::Terminal { terminal } => {
                let Some(thread) = place(command) else {
                    return false;
                };
                store.opened(thread, terminal);
            }
            _ => return false,
        }
        true
    }

    fn say(&self, link: Link) {
        let mut now = lock(&self.link);
        if *now != link {
            *now = link;
            drop(now);
            (self.changed)();
        }
    }

    async fn load(&self) -> Result<(), Error> {
        self.gaps.fetch_add(1, Ordering::SeqCst);
        let request = self.http.get(self.at("snapshot")).bearer_auth(&self.token);
        let snapshot: Snapshot = answer(request.timeout(Duration::from_secs(20))).await?;
        let mut open = lock(&self.open).clone();
        open.retain(|id| snapshot.threads.iter().any(|t| t.id == *id));
        {
            let mut store = lock(&self.store);
            store.details.retain(|id, _| open.contains(id));
            store.load(snapshot);
        }
        for thread in open {
            match self.ask(&ThreadCall::Open { thread }.into()).await {
                Ok(_) | Err(Error::Refused(_)) => {}
                Err(e) => return Err(e),
            }
        }
        (self.changed)();
        Ok(())
    }

    async fn run(self: Arc<Self>) {
        loop {
            let link = match self.follow().await {
                Err(Error::Unpaired) => Link::Unpaired,
                _ => Link::Offline,
            };
            self.gaps.fetch_add(1, Ordering::SeqCst);
            self.say(link);
            tokio::select! {
                () = tokio::time::sleep(RETRY) => {}
                () = self.wake.notified() => {}
            }
        }
    }

    async fn follow(self: &Arc<Self>) -> Result<(), Error> {
        let asked = self.http.get(self.at("stream")).header(APP, &self.app);
        let response = asked.bearer_auth(&self.token).send().await?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(Error::Unpaired);
        }
        let mut bytes = response.error_for_status()?.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        let (mut number, mut whole) = (0, false);
        loop {
            let next = tokio::select! {
                next = tokio::time::timeout(QUIET_LIMIT, bytes.next()) => next,
                () = self.wake.notified() => return Ok(()),
            };
            let Ok(Some(chunk)) = next else { return Ok(()) };
            buffer.extend_from_slice(&chunk?);
            let mut dirty = false;
            while let Some(end) = buffer.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buffer.drain(..=end).collect();
                if let Some(id) = line.strip_prefix(b"id:") {
                    number = std::str::from_utf8(id)
                        .ok()
                        .and_then(|id| id.trim().parse().ok())
                        .unwrap_or(0);
                }
                let Some(data) = line.strip_prefix(b"data:") else {
                    continue;
                };
                let Ok(event) = serde_json::from_slice::<Event>(data) else {
                    continue;
                };
                let resync = lock(&self.store).hear(number, event);
                if resync {
                    self.load().await?;
                    whole = true;
                    self.hears();
                    self.say(Link::Online);
                    self.eyes.again();
                    tokio::spawn(Arc::clone(self).deliver());
                }
                dirty = true;
            }
            if whole {
                self.hears();
            }
            if dirty {
                (self.changed)();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_answer_of_a_service_counts_as_heard() {
        let of = |e: Error| nobody_heard::<()>(&Err(e));
        assert!(!nobody_heard(&Ok(())) && of(Error::Offline(String::new())));
        assert!(!of(Error::Unpaired) && !of(Error::Unsure("500".into())) && !of(Error::Refused("no".into())));
    }

    #[test]
    fn a_token_only_travels_in_the_clear_to_this_machine() {
        assert_eq!(
            address("http://127.0.0.1:7795/").unwrap().as_str(),
            "http://127.0.0.1:7795/"
        );
        assert_eq!(address("mac.tail.ts.net").unwrap().as_str(), "https://mac.tail.ts.net/");
        for bad in [
            "http://mac.tail.ts.net",
            "http://127.0.0.1.evil.com",
            "ftp://127.0.0.1",
            "",
        ] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }
}
