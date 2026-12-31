use serde_json::{Value, json};
use shed_client::fake::{Server, World};
use shed_client::proto::{ErrorCode, EventKind, Input, Method, RpcError, RunParams, TerminalInfo, unframe};
use shed_ui_client::{Link, Session};
use shed_ui_core::call::StartThread;
use shed_ui_core::{
    Arg, Block, Body, Command, Detail, Outcome, Page, PageCall, Project, ProjectCall, Reply, Row, Status, Thread,
    ThreadCall,
};
use shed_ui_service::{Config, Hub, router};
use std::path::Path;
use std::process::Command as Shell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const DATABASE: &str = "shed-ui.sqlite";
pub const WAIT: Duration = Duration::from_secs(15);
const LOOK: Duration = Duration::from_millis(50);

pub struct Rig {
    pub shed: Server,
    pub dir: tempfile::TempDir,
    pub hub: Arc<Hub>,
    pub url: String,
    pub session: Session,
    pub runtime: tokio::runtime::Runtime,
}

pub static BELL: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

pub fn ring() {
    *BELL.0.lock().unwrap() += 1;
    BELL.1.notify_all();
}

pub fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let late = &AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (_done, over) = channel::<()>();
        scope.spawn(move || {
            if over.recv_timeout(WAIT * 2) == Err(RecvTimeoutError::Timeout) {
                late.store(true, Ordering::SeqCst);
            }
        });
        let mut look = Duration::from_millis(1);
        loop {
            let heard = *BELL.0.lock().unwrap();
            if let Some(found) = check() {
                return found;
            }
            let rings = BELL.0.lock().unwrap();
            drop(BELL.1.wait_timeout_while(rings, look, |now| *now == heard).unwrap());
            assert!(!late.load(Ordering::SeqCst), "timed out: {what}");
            look = (look * 2).min(LOOK);
        }
    })
}

pub fn run(w: &mut World, p: Value) -> Result<Value, RpcError> {
    let mut params: RunParams = serde_json::from_value(p).unwrap();
    if params.fork.is_some() {
        assert!(!params.replace && params.resume.is_none());
        params.labels.insert("lineage.kind".into(), "fork".into());
    }
    if params.effort.as_deref() == Some("default") {
        return Err(RpcError::new(
            ErrorCode::InvalidParams,
            "claude-acp takes no effort default",
        ));
    }
    let policy = params.policy;
    let name = w.run(params)?.name;
    ready(w, &name);
    let info = w.terminal(&name)?;
    info.session.as_mut().unwrap().policy = policy;
    Ok(json!(info))
}

/// The agent has what it was told, and shed answers in this way.
pub fn takes(w: &mut World, p: &Value, how: &str) -> Result<Value, RpcError> {
    let policy = p
        .get("policy")
        .or_else(|| p["to"].get("policy"))
        .filter(|p| !p.is_null());
    let session = w.terminal(p["name"].as_str().unwrap())?.session.as_mut();
    if let Some((session, policy)) = session.zip(policy).filter(|_| how != "restart_needed") {
        session.policy = serde_json::from_value(policy.clone()).unwrap();
    }
    Ok(json!(how))
}

pub fn takes_all(shed: &Server) {
    shed.handle(Method::Set, |w, p| takes(w, &p, "live"));
}

/// The agent of a terminal is ready now, and shed names its session.
pub fn ready(w: &mut World, name: &str) -> TerminalInfo {
    let session = json!({"id": "s1", "models": [["m1", "Model"]], "mode": "auto", "effort": "default",
        "modes": [["default", "Manual", ""], ["auto", "Auto", ""]], "commands": []});
    w.write(name, "ACP session ready\n");
    let info = w.terminal(name).unwrap();
    info.session = Some(serde_json::from_value(session.clone()).unwrap());
    let info = info.clone();
    let kind = merge(json!({"event": "session"}), &session);
    w.emit(name, serde_json::from_value(kind).unwrap());
    info
}

pub fn fake() -> Server {
    let shed = Server::start().unwrap();
    shed.answer(
        Method::Agents,
        json!([{"id": "claude-acp", "name": "Claude", "source": "built-in", "provider": null, "installed": {"id": "claude-acp",
            "version": "1.0.0", "distribution": "binary", "cmd": ["claude"], "name": "Claude"}},
            {"id": "codex-acp", "name": "Codex", "source": "built-in", "provider": null, "installed": {"id": "codex-acp",
            "version": "1.0.0", "distribution": "binary", "cmd": ["codex"], "name": "Codex"}}]),
    );
    shed.answer(Method::ModelsLs, json!([]));
    shed.answer(Method::ToolsCheck, json!({"servers": [], "missing": []}));
    shed.answer(Method::SessionsLs, json!([]));
    shed.handle(Method::Mode, |w, p| {
        let info = w.terminal(p["name"].as_str().unwrap())?;
        if let Some(session) = &mut info.session {
            session.mode = p["mode"].as_str().map(Into::into);
        }
        Ok(json!({}))
    });
    shed.handle(Method::Send, |_, _| {
        ring();
        Ok(json!({}))
    });
    shed.handle(Method::Run, run);
    shed
}

pub fn merge(mut a: serde_json::Value, b: &serde_json::Value) -> serde_json::Value {
    let extra = b.as_object().unwrap().clone();
    a.as_object_mut().unwrap().extend(extra);
    a
}

fn way(shed: &Server, data: &Path) -> std::path::PathBuf {
    let folder = shed.socket().parent().unwrap().file_name().unwrap();
    let way = data.with_file_name(folder);
    if way.symlink_metadata().is_err() {
        std::fs::hard_link(shed.socket(), &way).unwrap();
    }
    way
}

pub fn opened(shed: &Server, data: &Path, port: u16) -> Result<Arc<Hub>, shed_ui_service::Error> {
    Hub::open(Config {
        name: None,
        home: data.with_file_name("home"),
        data: data.to_owned(),
        shed: way(shed, data),
        gh: data.with_file_name("gh"),
        op: data.with_file_name("op"),
        ssh: data.with_file_name("ssh"),
        browser: Some(data.with_file_name("chrome")),
        bench: data.parent().map(Path::to_owned),
        port: Some(port),
        relay: Some(env!("CARGO_BIN_EXE_shed-ui-service").into()),
    })
}

pub fn serve(shed: &Server, data: &Path) -> (Arc<Hub>, String, Session, tokio::runtime::Runtime) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let address = listener.local_addr().unwrap();
    let hub = opened(shed, data, address.port()).unwrap();
    Arc::clone(&hub).follow();
    let url = format!("http://{address}");
    let app = router(Arc::clone(&hub));
    runtime.spawn(async move { axum::serve(listener, app).await });
    let token = std::fs::read_to_string(data.join("token")).unwrap();
    let session = Session::open(&url, &token, ring).unwrap();
    until("online", || {
        (session.link() == Link::Online && session.store().snapshot.shed.is_some()).then_some(())
    });
    (hub, url, session, runtime)
}

pub fn kept(rig: &Rig) -> std::path::PathBuf {
    drop(rig.hub.world());
    let data = rig.dir.path().join("again");
    std::fs::create_dir(&data).unwrap();
    let old = rig.dir.path().join("data");
    for file in std::fs::read_dir(&old).unwrap().flatten() {
        if !file.file_name().to_string_lossy().starts_with(DATABASE) {
            std::fs::copy(file.path(), data.join(file.file_name())).ok();
        }
    }
    let disk = rusqlite::Connection::open(old.join(DATABASE)).unwrap();
    disk.busy_timeout(WAIT).unwrap();
    let copy = data.join(DATABASE).display().to_string();
    disk.execute("VACUUM INTO ?1", [copy]).unwrap();
    data
}

pub fn rig() -> Rig {
    rig_with(fake())
}

pub fn rig_with(shed: Server) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let (hub, url, session, runtime) = serve(&shed, &dir.path().join("data"));
    Rig {
        shed,
        dir,
        hub,
        url,
        session,
        runtime,
    }
}

impl Rig {
    pub fn project(&self, repo: bool) -> Project {
        let path = self.dir.path().join("repo");
        std::fs::create_dir_all(&path).unwrap();
        if repo {
            let script = "git init -qb main && git config user.email t@example.com && git config user.name t \
                && echo one > a.txt && git add . && git commit -qm one";
            assert!(
                Shell::new("sh")
                    .args(["-c", script])
                    .current_dir(&path)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let path = path.display().to_string();
        let Reply::Project { project } = self.call(ProjectCall::Add { path }) else {
            panic!()
        };
        *project
    }

    pub fn call(&self, command: impl Into<Command>) -> Reply {
        self.session.call(command).unwrap()
    }

    pub fn start(&self, project: &Project, worktree: bool) -> Thread {
        let start = StartThread {
            project: Some(project.id.clone()),
            text: "Fix the login page".into(),
            agent: "claude-acp".into(),
            worktree,
            ..StartThread::default()
        };
        let Reply::Thread { thread } = self.call(ThreadCall::Start(start)) else {
            panic!()
        };
        self.call(ThreadCall::Open {
            thread: thread.id.clone(),
        });
        *thread
    }

    pub fn detail(&self, id: &str) -> Detail {
        self.session.store().details[id].clone()
    }

    pub fn emit(&self, id: &str, kind: serde_json::Value) {
        let kind: EventKind = serde_json::from_value(kind).unwrap();
        let name = format!("ui-{id}");
        until("the agent", || {
            let ready = self.shed.with(|w| w.terminal(&name).is_ok_and(|t| t.session.is_some()));
            ready.then_some(())
        });
        self.shed.with(|w| w.emit(&name, kind));
    }

    fn asks(&self, wanted: Method, id: &str) -> Vec<Value> {
        let name = format!("ui-{id}");
        let ours = |to: &Value| {
            let rest = to.as_str().and_then(|to| to.strip_prefix(&name));
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        };
        let seen = self.shed.seen().into_iter();
        let own = seen.filter(|(m, p)| *m == wanted && ours(&p["name"]));
        own.map(|(_, p)| p).collect()
    }

    /// What the program was asked for at each start of the agent of this thread
    pub fn starts(&self, id: &str) -> Vec<Value> {
        self.asks(Method::Run, id)
    }

    /// What the agent of this thread was sent, in order
    pub fn told(&self, id: &str) -> Vec<String> {
        let sent = self.asks(Method::Send, id).into_iter();
        sent.map(|p| p["text"].as_str().unwrap().to_owned()).collect()
    }

    /// What all agents were sent, in the order it arrived: two threads that start together have none
    pub fn prompts(&self) -> Vec<String> {
        let sent = self.shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
        sent.map(|(_, p)| p["text"].as_str().unwrap().to_owned()).collect()
    }

    pub fn turn(&self, id: &str, prompt: &str, reply: &str) {
        self.emit(id, json!({"event": "turn", "prompt": prompt, "agent": []}));
        self.emit(id, json!({"event": "text", "text": reply}));
        self.emit(id, json!({"event": "reply", "text": reply, "stop_reason": "end_turn"}));
    }

    pub fn page(&self, place: &str) -> Page {
        match self.call(PageCall::Show { place: place.into() }) {
            Reply::Page { page } => *page,
            other => panic!("{other:?}"),
        }
    }

    pub fn follow(&self, link: &str) -> Option<String> {
        match self.call(PageCall::Find { link: link.into() }) {
            Reply::Outcome { outcome } => outcome.place,
            other => panic!("{other:?}"),
        }
    }

    pub fn act(&self, act: &str, args: &[(&str, &str)]) -> Result<Outcome, shed_ui_client::Error> {
        let args = args.iter().map(|(key, value)| Arg {
            key: (*key).into(),
            value: (*value).into(),
        });
        let command = PageCall::Act {
            act: act.into(),
            args: args.collect(),
        };
        match self.session.call(command)? {
            Reply::Outcome { outcome } => Ok(outcome),
            other => panic!("{other:?}"),
        }
    }

    pub fn program(&self, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        let at = self.dir.path().join(name);
        std::fs::write(&at, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    pub fn gh(&self, script: &str) {
        let log = self.dir.path().join("gh.log");
        self.program("gh", &format!("echo \"$*\" >>'{}'\n{script}", log.display()));
    }

    pub fn refuse(&self, what: &str) -> rusqlite::Connection {
        let disk = rusqlite::Connection::open(self.dir.path().join("data").join(DATABASE)).unwrap();
        disk.busy_timeout(WAIT).unwrap();
        let full = format!("CREATE TRIGGER full BEFORE {what} BEGIN SELECT RAISE(ABORT, 'the disk is full'); END");
        disk.execute_batch(&full).unwrap();
        disk
    }

    pub fn op(&self, script: &str) {
        self.program("op", script);
    }

    pub fn asked(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("gh.log")).unwrap_or_default()
    }

    pub fn finish(&self, id: &str, prompt: &str, reply: &str) {
        self.turn(id, prompt, reply);
        until("idle", || {
            let store = self.session.store();
            store.thread(id).is_some_and(|t| t.status == Status::Idle).then_some(())
        });
    }
}

pub fn allow(disk: &rusqlite::Connection) {
    disk.execute_batch("DROP TRIGGER full").unwrap();
}

pub fn plain(sent: &str) -> String {
    match unframe(sent).and_then(|mut all| all.pop()) {
        Some(Input::Prompt(text) | Input::Steer { text, .. }) => text,
        _ => sent.to_owned(),
    }
}

pub fn texts(detail: &Detail) -> Vec<String> {
    let text = |b: &Body| match b {
        Body::User { text, .. } | Body::Assistant { text } | Body::Note { text } => Some(text.clone()),
        _ => None,
    };
    detail.items.iter().filter_map(|i| text(&i.body)).collect()
}

pub fn told_first(page: &Page) -> Page {
    let is_end = |b: &Block| matches!(b, Block::Section { title, .. } if title == "Details");
    let mut page = page.clone();
    let end = page.blocks.iter().position(is_end).unwrap_or(page.blocks.len());
    page.blocks.truncate(end);
    page
}

pub fn rows<'a>(page: &'a Page) -> Vec<&'a Row> {
    let row = |b: &'a Block| if let Block::Row(row) = b { Some(row) } else { None };
    page.blocks.iter().filter_map(row).collect()
}
