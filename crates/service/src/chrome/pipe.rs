use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use shed_ui_forge::text;

use crate::{Error, fail};

const RUN: &str = "exec \"$0\" \"$@\" 3<&0 4>&1 </dev/null >/dev/null 2>\"$SHED_UI_LOG\"";
const LIMIT: Duration = Duration::from_secs(45);
const FLAGS: [&str; 13] = [
    "--headless",
    "--remote-debugging-pipe",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--disable-sync",
    "--disable-background-networking",
    "--disable-component-update",
    "--mute-audio",
    "--hide-scrollbars",
    "--use-mock-keychain",
    "--password-store=basic",
    "--window-size=1280,800",
];

type Answer = Result<Value, String>;

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct State {
    input: Mutex<Option<ChildStdin>>,
    waits: Mutex<BTreeMap<u64, Sender<Answer>>>,
    loading: Mutex<BTreeSet<String>>,
    last: AtomicU64,
    gone: AtomicBool,
}

impl State {
    fn send(&self, session: Option<&str>, method: &str, params: &Value) -> Result<u64, Error> {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let mut ask = json!({"id": id, "method": method, "params": params});
        if let (Some(session), Some(ask)) = (session, ask.as_object_mut()) {
            ask.insert("sessionId".into(), session.into());
        }
        let mut line = ask.to_string().into_bytes();
        line.push(0);
        let mut input = held(&self.input);
        let input = input.as_mut().ok_or_else(|| Error("The browser is closed".into()))?;
        input.write_all(&line)?;
        Ok(id)
    }

    fn hear(&self, told: &Value) {
        if let Some(id) = told.get("id").and_then(Value::as_u64) {
            let waits = held(&self.waits).remove(&id);
            let answer = match told.pointer("/error/message").and_then(Value::as_str) {
                Some(why) => Err(why.to_owned()),
                None => Ok(told.get("result").cloned().unwrap_or_default()),
            };
            if let Some(waits) = waits {
                waits.send(answer).ok();
            }
            return;
        }
        let frame = || text(told, "/params/frameId");
        match text(told, "/method").as_str() {
            "Page.frameStartedLoading" => drop(held(&self.loading).insert(frame())),
            "Page.frameStoppedLoading" => drop(held(&self.loading).remove(&frame())),
            "Page.javascriptDialogOpening" => {
                let session = told.get("sessionId").and_then(Value::as_str);
                let no = json!({"accept": false});
                self.send(session, "Page.handleJavaScriptDialog", &no).ok();
            }
            _ => (),
        }
    }

    fn end(&self) {
        self.gone.store(true, Ordering::Relaxed);
        held(&self.waits).clear();
    }
}

/// A browser without a window, spoken to over two pipes.
pub struct Pipe {
    child: Mutex<Child>,
    state: Arc<State>,
}

impl Drop for Pipe {
    fn drop(&mut self) {
        held(&self.state.input).take();
        let mut child = held(&self.child);
        child.kill().ok();
        child.wait().ok();
    }
}

impl Pipe {
    pub fn start(program: &Path, folder: &Path) -> Result<Self, Error> {
        let profile = folder.join("profile");
        std::fs::create_dir_all(&profile)?;
        let log = folder.join("log");
        let mut child = Command::new("/bin/sh")
            .args(["-c", RUN])
            .arg(program)
            .args(FLAGS)
            .arg(format!("--user-data-dir={}", profile.display()))
            .env("SHED_UI_LOG", &log)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let state = Arc::new(State::default());
        *held(&state.input) = child.stdin.take();
        let out = child.stdout.take();
        let hears = Arc::clone(&state);
        std::thread::spawn(move || {
            for part in out
                .into_iter()
                .flat_map(|o| BufReader::new(o).split(0))
                .map_while(Result::ok)
            {
                if let Ok(told) = serde_json::from_slice(&part) {
                    hears.hear(&told);
                }
            }
            hears.end();
        });
        let pipe = Self {
            child: Mutex::new(child),
            state,
        };
        if pipe.call(None, "Browser.getVersion", &json!({})).is_err() {
            let said = std::fs::read_to_string(&log).unwrap_or_default();
            let last = said
                .lines()
                .rfind(|l| !l.trim().is_empty())
                .unwrap_or("it ended at once");
            return fail(format!("The browser for agents did not start: {last}"));
        }
        Ok(pipe)
    }

    pub fn alive(&self) -> bool {
        !self.state.gone.load(Ordering::Relaxed)
    }

    /// Ask it something, about one page or as a whole.
    pub fn call(&self, session: Option<&str>, method: &str, params: &Value) -> Result<Value, Error> {
        let (tell, hear) = channel();
        let id = {
            let mut waits = held(&self.state.waits);
            let id = self.state.send(session, method, params)?;
            waits.insert(id, tell);
            id
        };
        if !self.alive() {
            held(&self.state.waits).remove(&id);
        }
        let answer = hear.recv_timeout(LIMIT);
        held(&self.state.waits).remove(&id);
        match answer {
            Ok(answer) => answer.map_err(Error),
            Err(_) if self.alive() => fail("The page took too long"),
            Err(_) => fail("The browser for agents ended"),
        }
    }

    pub fn loading(&self, page: &str) -> bool {
        held(&self.state.loading).contains(page)
    }
}
