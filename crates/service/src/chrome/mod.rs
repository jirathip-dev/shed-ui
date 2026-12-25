mod get;
mod pipe;
mod touch;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use shed_ui_core::job::site;
use shed_ui_core::{Did, Work, applet};
use shed_ui_forge::text;

pub use get::{fetch, own};
use pipe::Pipe;

use crate::hub::Hub;
use crate::{Error, fail, now};

const IDLE: u64 = 15 * 60;
const LOADS: Duration = Duration::from_secs(20);
const SETTLES: Duration = Duration::from_millis(400);
const LOOKS: Duration = Duration::from_millis(100);
const STAY: &str = "(() => { \
    window.open = (to) => { if (to) location.href = new URL(to, location.href).href; return null; }; \
    addEventListener('click', (e) => { \
      const link = e.composedPath().find((n) => n.tagName === 'A' && n.target); \
      if (link) link.target = '_self'; \
    }, true); })()";

#[derive(Clone)]
struct Leaf {
    page: String,
    session: String,
    context: String,
    url: String,
    used: u64,
}

#[derive(Default)]
struct Rack {
    pipe: Option<Arc<Pipe>>,
    leaves: BTreeMap<String, Leaf>,
}

/// The pages agents have open while no app shows them.
#[derive(Default)]
pub struct Desk(Mutex<Rack>);

impl Desk {
    fn rack(&self) -> MutexGuard<'_, Rack> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn has(&self, thread: &str) -> bool {
        let mut rack = self.rack();
        if rack.pipe.as_ref().is_some_and(|p| !p.alive()) {
            *rack = Rack::default();
        }
        rack.leaves.contains_key(thread)
    }

    /// The threads with a page, and its address.
    pub fn open(&self) -> Vec<(String, String)> {
        let rack = self.rack();
        rack.leaves.iter().map(|(t, l)| (t.clone(), l.url.clone())).collect()
    }

    /// Close the page of a thread, and the browser after the last one.
    pub fn close(&self, thread: &str) {
        let ended = {
            let mut rack = self.rack();
            let leaf = rack.leaves.remove(thread);
            let last = rack.leaves.is_empty();
            let pipe = if last { rack.pipe.take() } else { rack.pipe.clone() };
            leaf.zip(pipe)
        };
        if let Some((leaf, pipe)) = ended {
            let context = json!({"browserContextId": leaf.context});
            pipe.call(None, "Target.disposeBrowserContext", &context).ok();
        }
    }

    fn old(&self, now: u64) -> Vec<String> {
        let rack = self.rack();
        let idle = rack.leaves.iter().filter(|(_, l)| l.used + IDLE < now);
        idle.map(|(t, _)| t.clone()).collect()
    }

    fn used(&self, thread: &str, url: &str, now: u64) {
        if let Some(leaf) = self.rack().leaves.get_mut(thread) {
            url.clone_into(&mut leaf.url);
            leaf.used = now;
        }
    }
}

fn open_leaf(pipe: &Pipe) -> Result<Leaf, Error> {
    let context = pipe.call(None, "Target.createBrowserContext", &json!({"disposeOnDetach": true}))?;
    let context = text(&context, "/browserContextId");
    let no = json!({"behavior": "deny", "browserContextId": context});
    pipe.call(None, "Browser.setDownloadBehavior", &no)?;
    let new = json!({"url": "about:blank", "browserContextId": context});
    let page = text(&pipe.call(None, "Target.createTarget", &new)?, "/targetId");
    let join = json!({"targetId": page, "flatten": true});
    let session = text(&pipe.call(None, "Target.attachToTarget", &join)?, "/sessionId");
    pipe.call(Some(&session), "Page.enable", &json!({}))?;
    let stay = json!({"source": STAY});
    pipe.call(Some(&session), "Page.addScriptToEvaluateOnNewDocument", &stay)?;
    Ok(Leaf {
        page,
        session,
        context,
        url: String::new(),
        used: now(),
    })
}

fn run(pipe: &Pipe, leaf: &Leaf, script: &str) -> Result<String, String> {
    let ask = json!({"expression": script, "returnByValue": true, "userGesture": true});
    let told = pipe
        .call(Some(&leaf.session), "Runtime.evaluate", &ask)
        .map_err(|e| e.0)?;
    if told.get("exceptionDetails").is_some() {
        return Err(text(&told, "/exceptionDetails/exception/description"));
    }
    Ok(match told.pointer("/result/value") {
        Some(Value::String(said)) => said.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    })
}

fn address(pipe: &Pipe, leaf: &Leaf) -> String {
    run(pipe, leaf, "location.href").unwrap_or_default()
}

fn settle(pipe: &Pipe, page: &str) {
    let until = Instant::now() + LOADS;
    std::thread::sleep(SETTLES);
    while pipe.loading(page) && Instant::now() < until {
        std::thread::sleep(LOOKS);
    }
}

impl Hub {
    pub fn browsers(&self) -> PathBuf {
        self.config.data.join("chrome")
    }

    /// The browser agents can use while no app is open.
    pub fn browser(&self) -> Option<PathBuf> {
        get::find(self.config.browser.as_deref(), &self.browsers())
    }

    pub fn has_leaf(&self, thread: &str) -> bool {
        self.chrome.has(thread)
    }

    fn leaf(&self, thread: &str, opens: bool) -> Result<(Arc<Pipe>, Leaf), Error> {
        let had = self.chrome.has(thread);
        let mut rack = self.chrome.rack();
        if had && let (Some(pipe), Some(leaf)) = (rack.pipe.clone(), rack.leaves.get(thread).cloned()) {
            return Ok((pipe, leaf));
        }
        let Some(program) = self.browser() else {
            return fail(
                "No app with a browser is open, and this computer has no browser for agents. Ask the person to open \
                 shed-ui on the Mac, or to get a browser under Settings, Agents' browser",
            );
        };
        if !opens {
            return fail("No page is open. Use browser_open first");
        }
        let pipe = match &rack.pipe {
            Some(pipe) => Arc::clone(pipe),
            None => Arc::new(Pipe::start(&program, &self.browsers())?),
        };
        rack.pipe = Some(Arc::clone(&pipe));
        let leaf = open_leaf(&pipe)?;
        rack.leaves.insert(thread.to_owned(), leaf.clone());
        drop(rack);
        Ok((pipe, leaf))
    }

    /// Do an agent's work in a browser without a window.
    pub fn browse_alone(&self, thread: &str, on: Option<&str>, work: &Work) -> Result<Did, Error> {
        let (pipe, leaf) = self.leaf(thread, matches!(work, Work::Open { .. }))?;
        if on.is_some() && on != site(&address(&pipe, &leaf)).as_deref() {
            return fail("The page went to another site meanwhile. Look at it again");
        }
        let ask = |method: &str, params: &Value| pipe.call(Some(&leaf.session), method, params);
        let mut did = Did::default();
        match work {
            Work::Open { url } => {
                let why = text(&ask("Page.navigate", &json!({"url": url}))?, "/errorText");
                if !why.is_empty() {
                    return fail(format!("The page did not open: {why}"));
                }
            }
            Work::Back => drop(run(&pipe, &leaf, "history.back()")),
            Work::Reload => drop(ask("Page.reload", &json!({}))?),
            Work::Picture => {
                let told = ask("Page.captureScreenshot", &json!({"format": "png"}))?;
                let bytes = applet::unfold(&text(&told, "/data")).filter(|b| !b.is_empty());
                let bytes = bytes.ok_or_else(|| Error("The page gave no picture".into()))?;
                did.upload = Some(self.keep_upload("Page.png", &bytes)?);
            }
            _ => {
                let script = work.script().unwrap_or_default();
                did = Did::said(run(&pipe, &leaf, &script));
            }
        }
        if work.moves() {
            settle(&pipe, &leaf.page);
        }
        did.url = address(&pipe, &leaf);
        self.chrome.used(thread, &did.url, now());
        self.renew_glass(thread);
        did.error.clone().map_or(Ok(did), fail)
    }
}
