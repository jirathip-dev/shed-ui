use crate::commands::{Ear, QUIET, check, later, leaves, of, state, waits, writes};
use crate::rig::{Rig, kept, rig, serve, takes_all, until};
use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::{Access, Body, BrowserCall, Did, InputKind, Reply, Status, ThreadCall, Work, WriteCall};
use std::collections::BTreeSet;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;

pub struct Agent {
    at: String,
    path: String,
    pass: String,
}

impl Agent {
    pub fn of(rig: &Rig, thread: &str) -> Self {
        let start = until("the start", || rig.starts(thread).first().cloned());
        let server = &start["tools"]["servers"][0];
        let url = server["url"].as_str().unwrap().strip_prefix("http://").unwrap();
        let (at, path) = url.split_once('/').unwrap();
        Self {
            at: at.to_owned(),
            path: format!("/{path}"),
            pass: server["headers"]["Authorization"]["plain"].as_str().unwrap().to_owned(),
        }
    }

    fn sent(&self, message: &Value) -> TcpStream {
        let mut stream = TcpStream::connect(&self.at).unwrap();
        let body = message.to_string();
        write!(
            stream,
            "POST {} HTTP/1.0\r\nHost: {}\r\nAuthorization: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            self.path,
            self.at,
            self.pass,
            body.len()
        )
        .unwrap();
        stream
    }

    fn say(&self, message: &Value) -> (String, Value) {
        let mut stream = self.sent(message);
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        let body = body.lines().map(|l| l.strip_prefix("data: ").unwrap_or(l));
        let value = body.filter_map(|l| serde_json::from_str(l).ok()).next_back();
        (head.lines().next().unwrap().to_owned(), value.unwrap_or_default())
    }

    fn ask(&self, method: &str, params: &Value) -> Value {
        self.say(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .1["result"]
            .clone()
    }

    pub fn call(&self, name: &str, given: &Value) -> (bool, String) {
        let result = self.ask("tools/call", &json!({"name": name, "arguments": given}));
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        (!result["isError"].as_bool().unwrap(), text)
    }
}

pub fn card(rig: &Rig, id: &str) -> String {
    until("the card", || rig.detail(id).approval.map(|a| a.id))
}

pub fn busy(rig: &Rig) -> String {
    let id = rig.start(&rig.project(false), false).id;
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    id
}

#[test]
fn an_agent_gets_a_secret_in_a_private_file_and_nobody_else_can_ask() {
    let rig = rig();
    let id = busy(&rig);
    let agent = Agent::of(&rig, &id);
    let hello = agent.ask("initialize", &json!({"protocolVersion": "2025-03-26"}));
    assert_eq!(hello["protocolVersion"], "2025-03-26");
    let tools = agent.ask("tools/list", &json!({}));
    let names = tools["tools"].as_array().unwrap().iter().map(|t| &t["name"]);
    assert!(names.into_iter().any(|n| n == "ask_secret"));
    let quiet = agent.say(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    assert!(quiet.0.contains("202"), "{}", quiet.0);
    let stranger = Agent {
        at: agent.at.clone(),
        path: format!("{}x", agent.path),
        pass: agent.pass.clone(),
    };
    let refused = stranger.say(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    assert!(refused.0.contains("401"), "{}", refused.0);

    let wants = json!({"title": "Staging token", "reason": "To deploy", "names": ["USER", "../TOKEN"]});
    let (given, asks) = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("ask_secret", &wants));
        let ask = card(&rig, &id);
        let thread = rig.detail(&id).thread;
        assert_eq!(thread.status, Status::Approval);
        let answer = ThreadCall::Answer {
            thread: id.clone(),
            approval: ask.clone(),
            asking: None,
            choice: "fill".into(),
        };
        let Reply::Outcome { outcome } = rig.call(answer) else {
            panic!()
        };
        let form = outcome.ask.unwrap();
        assert!(form.inputs.iter().all(|i| i.kind == InputKind::Secret));
        let sent = [
            ("thread", id.as_str()),
            ("ask", &ask),
            ("TOKEN", "s3cret"),
            ("USER", ""),
        ];
        assert!(rig.act(&form.act, &sent).is_ok());
        assert!(rig.act(&form.act, &sent).is_err());
        (waiting.join().unwrap(), thread.asks)
    });
    assert_eq!(asks.as_deref(), Some("Staging token"));
    let path = PathBuf::from(given.1.lines().find_map(|l| l.strip_prefix("TOKEN: ")).unwrap());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "s3cret");
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(given.0 && given.1.contains("USER: left empty") && !given.1.contains("s3cret"));
    until("working again", || {
        let detail = rig.detail(&id);
        (detail.approval.is_none() && detail.thread.status == Status::Working).then_some(())
    });
    rig.call(ThreadCall::Delete {
        thread: id,
        remove_worktree: false,
    });
    assert!(!path.exists());
}

#[test]
fn a_thread_whose_own_card_went_with_a_restart_works_on() {
    let rig = rig();
    let id = busy(&rig);
    let agent = Agent::of(&rig, &id);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("ask_secret", &json!({"title": "Token", "reason": "To deploy"})));
        card(&rig, &id);
        let (_hub, _url, session, _runtime) = serve(&rig.shed, &kept(&rig));
        let status = session.store().thread(&id).unwrap().status;
        rig.emit(
            &id,
            json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
        );
        assert!(!waiting.join().unwrap().0);
        assert_eq!(status, Status::Working);
    });
}

#[test]
fn an_agent_hears_that_the_person_declined_or_the_turn_ended() {
    let rig = rig();
    let id = busy(&rig);
    let agent = Agent::of(&rig, &id);
    let wants = json!({"title": "Token", "reason": "To deploy"});
    assert_eq!(
        agent.call("ask_secret", &json!({"title": "Token"})),
        (false, "Give reason".into())
    );
    let end: [&dyn Fn(&str); 2] = [
        &|ask| {
            rig.call(ThreadCall::Answer {
                thread: id.clone(),
                approval: ask.to_owned(),
                asking: None,
                choice: "decline".into(),
            });
        },
        &|_| {
            rig.emit(
                &id,
                json!({"event": "reply", "text": "Done", "stop_reason": "end_turn"}),
            );
        },
    ];
    for end in end {
        let told = std::thread::scope(|scope| {
            let waiting = scope.spawn(|| agent.call("ask_secret", &wants));
            end(&card(&rig, &id));
            waiting.join().unwrap()
        });
        assert!(
            !told.0 && told.1.starts_with("The person did not give it"),
            "{}",
            told.1
        );
        until("no card", || rig.detail(&id).approval.is_none().then_some(()));
    }
    assert!(rig.act("tool.own", &[("group", "secrets")]).is_ok());
    let off = agent.call("ask_secret", &wants);
    assert_eq!(off, (false, "There is no such tool".into()));
}

fn working(rig: &Rig, id: &str) {
    until("the turn", || {
        (rig.session.store().thread(id)?.status == Status::Working).then_some(())
    });
}

#[test]
fn an_agent_hands_work_over_and_hears_the_answer_while_the_person_can_follow_it() {
    let rig = rig();
    let id = busy(&rig);
    let agent = Agent::of(&rig, &id);
    let work = json!({"prompt": "Count the files", "title": "Counting"});
    let answer = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("delegate", &work));
        let task = until("the task", || rig.session.store().asides(&id).pop());
        assert!(task.task && !task.worktree && task.title == "Counting");
        rig.call(ThreadCall::Open {
            thread: task.id.clone(),
        });
        rig.emit(
            &task.id,
            json!({"event": "turn", "prompt": "Count the files", "agent": []}),
        );
        working(&rig, &task.id);
        let own = Agent::of(&rig, &task.id).call("delegate", &work);
        assert_eq!(own.1, "You already work for another agent. Do this yourself");
        rig.emit(&task.id, json!({"event": "text", "text": "There are three"}));
        rig.emit(
            &task.id,
            json!({"event": "reply", "text": "There are three", "stop_reason": "end_turn"}),
        );
        waiting.join().unwrap()
    });
    assert!(
        answer.0 && answer.1.ends_with("Its last answer:\n\nThere are three"),
        "{}",
        answer.1
    );

    let quick = agent.call("delegate", &json!({"prompt": "Look", "wait": false, "agent": "nobody"}));
    assert!(!quick.0, "{}", quick.1);
    let quick = agent.call("delegate", &json!({"prompt": "Look", "wait": false}));
    let task = quick.1.rsplit(' ').next().unwrap().to_owned();
    crate::late::handed(&rig, &task, "Look");
    rig.emit(&task, json!({"event": "turn", "prompt": "Look", "agent": []}));
    working(&rig, &task);
    let halted = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("thread_read", &json!({"thread": task, "wait": true})));
        rig.call(ThreadCall::Stop { thread: id.clone() });
        rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "cancelled"}));
        waiting.join().unwrap()
    });
    assert_eq!(halted, (false, "The person stopped this turn".into()));
    let sent = rig.shed.seen().into_iter().filter(|(m, _)| *m == Method::Send);
    let cancelled = sent.filter(|(_, p)| p["text"].as_str().unwrap().contains("cancel"));
    let names: BTreeSet<_> = cancelled.map(|(_, p)| p["name"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, BTreeSet::from([format!("ui-{task}"), format!("ui-{id}")]));
}

#[test]
fn an_agent_directs_no_thread_that_may_do_more_and_schedules_with_its_own_rights() {
    let rig = rig();
    let project = rig.project(false);
    let free = rig.start(&project, false).id;
    rig.finish(&free, "Fix the login page", "Done");
    takes_all(&rig.shed);
    rig.call(ThreadCall::SetAccess {
        thread: free.clone(),
        access: Access::Full,
    });
    let id = rig.start(&project, false).id;
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    let agent = Agent::of(&rig, &id);
    let refused = agent.call("thread_send", &json!({"thread": free, "text": "Delete it"}));
    assert!(!refused.0 && refused.1.contains("only the person"), "{}", refused.1);
    assert!(agent.call("thread_read", &json!({"thread": free})).1.contains("Done"));
    let listed = agent.call("threads", &json!({})).1;
    assert!(listed.contains(&free) && listed.contains("claude-acp"), "{listed}");
    let started = agent.call("thread_start", &json!({"prompt": "Write docs", "project": "repo"}));
    let new = started.1.strip_prefix("Started as thread ").unwrap().to_owned();
    let new = until("the thread", || rig.session.store().thread(&new).cloned());
    assert_eq!((new.access, new.parent, new.task), (Access::Ask, None, false));
    assert!(agent.call("thread_change", &json!({"title": "Better"})).0);
    until("the title", || {
        (rig.session.store().thread(&id)?.title == "Better").then_some(())
    });

    let task = json!({"name": "Sweep", "prompt": "Tidy up", "when": "every", "minutes": 90});
    let saved = agent.call("task_save", &task);
    assert!(saved.0 && saved.1.contains("Sweep (Every 90 minutes"), "{}", saved.1);
    let kept = rig.hub.schedules().pop().unwrap();
    assert_eq!((kept.access, kept.project), (Access::Ask, Some(project.id)));
    assert!(agent.call("task_remove", &json!({"id": kept.id})).0);
    assert_eq!(rig.hub.schedules(), []);
}

#[test]
fn a_worktree_for_handed_over_work_goes_with_its_thread() {
    let rig = rig();
    let id = rig.start(&rig.project(true), false).id;
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    let work = json!({"prompt": "Look", "wait": false, "worktree": true});
    let started = Agent::of(&rig, &id).call("delegate", &work).1;
    let task = started.rsplit(' ').next().unwrap();
    let task = until("the task", || rig.session.store().thread(task).cloned());
    let path = PathBuf::from(&task.cwd);
    rig.emit(&task.id, json!({"event": "turn", "prompt": "Look", "agent": []}));
    assert!(task.worktree && path.join("a.txt").exists());
    rig.call(ThreadCall::Delete {
        thread: id,
        remove_worktree: true,
    });
    assert!(!path.exists() && rig.session.store().thread(&task.id).is_none());
}

fn page(rig: &Rig, url: &str, text: &str) -> Work {
    let job = until("the job", || rig.session.store().jobs.pop_back());
    rig.call(BrowserCall::Take { id: job.id.clone() });
    assert!(rig.session.call(BrowserCall::Take { id: job.id.clone() }).is_err());
    let did = Did {
        url: url.into(),
        text: text.into(),
        ..Did::default()
    };
    rig.call(BrowserCall::Did { id: job.id, did });
    job.work
}

#[test]
fn an_agent_uses_the_page_beside_its_thread_and_asks_before_a_new_site() {
    let rig = rig();
    let id = busy(&rig);
    let agent = Agent::of(&rig, &id);
    let local = "http://localhost:3000/";
    let opened = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("browser_open", &json!({"url": "3000"})));
        let open = page(&rig, local, "");
        assert!(matches!(open, Work::Open { url } if url == "http://localhost:3000"));
        page(&rig, local, "");
        assert_eq!(page(&rig, local, "[1] button \"Go\""), Work::Look);
        waiting.join().unwrap()
    });
    assert_eq!(opened, (true, "[1] button \"Go\"".into()));

    let other = "https://example.com/inbox";
    let refused = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("browser_act", &json!({"do": "press", "at": 1, "name": "Go"})));
        page(&rig, other, "Private words");
        let card = until("the card", || rig.detail(&id).approval);
        assert!(card.detail.contains("https://example.com "));
        rig.call(ThreadCall::Answer {
            thread: id.clone(),
            approval: card.id,
            asking: None,
            choice: "decline".into(),
        });
        waiting.join().unwrap()
    });
    assert_eq!(refused, (false, "The person did not allow that site".into()));

    let allowed = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("browser_act", &json!({"do": "run", "text": "1 + 1"})));
        page(&rig, other, "");
        rig.call(ThreadCall::Answer {
            thread: id.clone(),
            approval: card(&rig, &id),
            asking: None,
            choice: "fill".into(),
        });
        let run = page(&rig, other, "2");
        assert_eq!(run, Work::Run { script: "1 + 1".into() });
        waiting.join().unwrap()
    });
    assert_eq!(allowed, (true, "2".into()));
    let missing = agent.call("browser_act", &json!({"do": "press"}));
    assert_eq!(
        missing,
        (
            false,
            "Give the number of the element as at, and its name as name".into()
        )
    );
}

#[test]
fn an_agent_draws_a_chart_in_its_thread() {
    let rig = rig();
    let id = busy(&rig);
    let agent = Agent::of(&rig, &id);
    let mut given = json!({"title": "Builds", "shape": "bars", "names": ["Mon", 2], "unit": "s",
        "series": [{"name": "Time", "values": [3, 4.5]}]});
    assert!(agent.call("chart", &given).0);
    let drawn = until("the chart", || {
        rig.detail(&id).items.into_iter().find_map(|i| match i.body {
            Body::Chart(graph) => Some(graph),
            _ => None,
        })
    });
    assert_eq!((drawn.title.as_str(), drawn.said(1).as_str()), ("Builds", "2: 4.5 s"));
    given["series"][0]["values"] = json!([3, "many"]);
    assert_eq!(
        agent.call("chart", &given),
        (false, "Every value has to be a number".into())
    );
    given["series"][0]["values"] = json!([3]);
    assert!(!agent.call("chart", &given).0);
}

#[test]
fn an_agent_shows_a_page_with_pictures_only_from_where_it_may_read() {
    let rig = rig();
    let id = busy(&rig);
    let agent = Agent::of(&rig, &id);
    let folder = PathBuf::from(rig.detail(&id).thread.cwd);
    let outside = rig.dir.path().join("secret.png");
    for path in [&folder.join("in.png"), &outside] {
        std::fs::write(path, "Man").unwrap();
    }
    std::fs::write(folder.join("notes.txt"), "x").unwrap();
    std::os::unix::fs::symlink(&outside, folder.join("link.png")).unwrap();
    let show = |path: &str| {
        let html = "<h1>Before</h1><img src=\"picture:one\">";
        agent.call(
            "show_page",
            &json!({"title": "Two looks", "html": html, "pictures": {"one": path}}),
        )
    };
    assert_eq!(rig.detail(&id).thread.access, Access::Ask);
    for bad in [outside.to_str().unwrap(), "link.png", "notes.txt", "none.png"] {
        assert!(!show(bad).0, "{bad}");
    }
    assert!(show("in.png").0);
    let shown = until("the page", || {
        rig.detail(&id).items.into_iter().find_map(|i| match i.body {
            Body::Sketch(sketch) => Some(sketch),
            _ => None,
        })
    });
    assert_eq!((shown.title.as_str(), shown.words.as_str()), ("Two looks", "Before"));
    assert!(shown.file.ends_with("/two-looks.html"), "{}", shown.file);
    let html = std::fs::read_to_string(rig.dir.path().join("data/uploads").join(&shown.file)).unwrap();
    assert_eq!(html, "<h1>Before</h1><img src=\"data:image/png;base64,TWFu\">");
}

#[test]
fn a_key_in_a_prompt_goes_to_a_private_file() {
    let rig = rig();
    let key = ["ghp_", "aB3dE5gH7jK9mN1p"].concat();
    let hide = |thread: Option<String>| {
        let text = format!("Use GITHUB_TOKEN={key} for this");
        rig.session.call(WriteCall::Hide { thread, text })
    };
    assert!(hide(Some("nobody".into())).is_err());
    let Reply::Text { text } = hide(None).unwrap() else {
        panic!()
    };
    assert!(text.starts_with("Use GITHUB_TOKEN (in the private file ") && !text.contains(&key));
    let path = text.split_once("file ").unwrap().1.split_once(": use").unwrap().0;
    assert_eq!(std::fs::read_to_string(path).unwrap(), key);
    assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
}

pub fn waits_on(rig: &Rig, own: &str, count: usize) {
    until("the agent's waits", || {
        let world = rig.hub.world();
        (world.threads[own].record.left.waits.len() == count).then_some(())
    });
}

pub fn after_command() -> (Rig, String, Agent, String) {
    let (rig, id) = leaves(&[check()]);
    let agent = Agent::of(&rig, &id);
    let other = rig.start(&rig.project(false), false).id;
    crate::over::begins(&rig, &other, "Fix the login page");
    state(&rig, &id, &[]);
    (rig, id, agent, other)
}

#[test]
fn an_agent_that_goes_on_waits_for_an_answer_even_before_shed_reports_its_tool() {
    for (speaks, finished) in [(true, false), (false, false), (false, true)] {
        let (rig, id, agent, other) = after_command();
        let mut ear = Ear::of(&rig, &id);
        if finished {
            assert!(later(&rig, &id, crate::commands::GRACE).finished.is_some());
            assert_eq!(ear.told(), ["Finished"]);
        }
        if speaks {
            writes(&rig, &id);
        }
        let read = json!({"thread": other, "wait": true});
        let answer = std::thread::scope(|scope| {
            let waiting = scope.spawn(|| agent.call("thread_read", &read));
            waits_on(&rig, &id, 1);
            assert!(waits(&of(&rig, &id)));
            state(&rig, &id, &[]);
            assert!(waits(&later(&rig, &id, QUIET)));
            assert!(!waiting.is_finished());
            writes(&rig, &other);
            crate::answers::ends(&rig, &other);
            waiting.join().unwrap()
        });
        assert!(answer.0 && answer.1.ends_with("It is fine"), "{answer:?}");
        assert_eq!(ear.told(), [""; 0]);
        assert!(waits(&of(&rig, &id)));
        assert!(later(&rig, &id, QUIET).finished.is_some());
        later(&rig, &id, QUIET * 2);
        assert_eq!(ear.told(), ["Finished"]);
    }
}

fn interrupted(why: &str, interrupt: impl FnOnce(&Rig, &str)) {
    let (rig, id, agent, other) = after_command();
    let read = json!({"thread": other, "wait": true});
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("thread_read", &read));
        waits_on(&rig, &id, 1);
        interrupt(&rig, &id);
        assert_eq!(waiting.join().unwrap(), (false, why.into()));
    });
}

#[test]
fn a_wait_after_a_command_ends_only_names_the_person_for_their_stop() {
    interrupted("The person stopped this turn", |rig, id| rig.hub.stop(id).unwrap());
    interrupted("Another turn began since then", |rig, id| {
        crate::queue::send(rig, id, "Look again", false);
    });
    interrupted("That turn is over", |rig, id| crate::over::exits(rig, id, 0));
}

#[test]
fn one_answer_does_not_end_another_wait_of_the_same_agent() {
    let (rig, id, agent, other) = after_command();
    let work = json!({"prompt": "Check it again"});
    let read = json!({"thread": other, "wait": true});
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("thread_read", &read));
        let task = scope.spawn(|| agent.call("delegate", &work));
        waits_on(&rig, &id, 2);
        let helper = until("the helper", || rig.hub.tasks(&id).pop());
        crate::late::handed(&rig, &helper.id, "Check it again");
        crate::answers::ends(&rig, &other);
        assert!(waiting.join().unwrap().0);
        assert!(waits(&later(&rig, &id, QUIET)));
        rig.turn(&helper.id, "Check it again", "All good");
        let (fine, said) = task.join().unwrap();
        assert!(fine && said.ends_with("All good"), "{said}");
    });
}

#[test]
fn an_agent_can_send_and_wait_after_its_command_ends() {
    let (rig, id, agent, other) = after_command();
    crate::answers::ends(&rig, &other);
    let send = json!({"thread": other, "text": "Count again", "wait": true});
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| agent.call("thread_send", &send));
        crate::late::handed(&rig, &other, "Count again");
        assert!(waits(&later(&rig, &id, QUIET)));
        rig.turn(&other, "Count again", "Four");
        let (fine, said) = waiting.join().unwrap();
        assert!(fine && said.ends_with("Four"), "{said}");
    });
}

#[test]
fn a_client_that_goes_away_leaves_no_wait_behind() {
    let (rig, id, agent, other) = after_command();
    let read = json!({"name": "thread_read", "arguments": {"thread": other, "wait": true}});
    let stream = agent.sent(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": read}));
    waits_on(&rig, &id, 1);
    assert!(waits(&later(&rig, &id, QUIET)));
    drop(stream);
    writes(&rig, &other);
    waits_on(&rig, &id, 0);
    assert!(waits(&of(&rig, &id)));
    assert!(later(&rig, &id, QUIET).finished.is_some());
    assert_eq!(of(&rig, &other).status, Status::Working);
}
