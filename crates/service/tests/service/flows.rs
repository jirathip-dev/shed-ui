use std::process::Command as Shell;

use crate::queue::{cancelled, send};
use crate::rig::{Rig, kept, rig, ring, rows, serve, until};
use crate::turns::{idle, sent};
use serde_json::{Value, json};
use shed_ui_core::{Status, ThreadCall};
use shed_ui_service::Hub;

pub fn listen(rig: &Rig, hub: &Hub) {
    let mut bell = hub.runs_bell();
    rig.runtime.spawn(async move {
        while bell.changed().await.is_ok() {
            ring();
        }
    });
}

pub fn write(rig: &Rig, name: &str, code: &str) {
    rig.act("flow.on", &[]).unwrap();
    rig.act("flow.save", &[("name", name), ("code", code)]).unwrap();
}

pub fn body(code: &str) -> String {
    format!("export default {{ async run(w, given) {{ {code} }} }};")
}

pub fn start(rig: &Rig, name: &str) -> String {
    let place = rig.act("flow.run", &[("name", name)]).unwrap().place.unwrap();
    place.strip_prefix("flowrun/").unwrap().to_owned()
}

fn shown(rig: &Rig, id: &str) -> Value {
    serde_json::to_value(rig.hub.flow(id).unwrap()).unwrap()
}

pub fn stands(rig: &Rig, id: &str, state: &str) -> Value {
    rig.hub.move_flows();
    until(state, || Some(shown(rig, id)).filter(|f| f["state"] == state))
}

pub fn take_along(rig: &Rig, hub: &Hub, id: &str) {
    std::fs::create_dir_all(hub.flow_folder()).unwrap();
    let copy = rig.hub.flow(id).unwrap().code;
    std::fs::copy(rig.hub.flow_folder().join(&copy), hub.flow_folder().join(&copy)).unwrap();
}

pub fn works(hub: &Hub, id: &str, step: &str) -> Option<String> {
    let mut flow = hub.flow(id).unwrap();
    flow.mark(step).and_then(|m| m.works.clone())
}

fn asks(rig: &Rig, id: &str) -> usize {
    until("the question", || {
        Some(rig.hub.flow(id).unwrap().asks().count()).filter(|c| *c > 0)
    })
}

fn only_tools(rig: &Rig, id: &str, prompt: &str) {
    rig.emit(id, json!({"event": "turn", "prompt": prompt, "agent": []}));
    rig.emit(
        id,
        json!({"event": "tool_call", "id": "c1", "title": "ls", "status": "completed"}),
    );
    rig.emit(id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
}

fn answer(rig: &Rig, id: &str, step: &str, choice: &str) -> Result<(), String> {
    let args = [("id", id), ("step", step), ("choice", choice)];
    rig.act("flow.answer", &args).map(drop).map_err(|e| e.to_string())
}

#[test]
fn a_step_is_done_once_although_the_run_waits_and_the_service_starts_again() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let code = body(
        "const n = await w.step('count', () => { w.store.set('n', (w.store.get('n') ?? 0) + 1); return w.store.get('n') });
         w.title('Release ' + given);
         const [a] = await Promise.all([
            w.ask('ship', { title: 'Ship it?', choices: ['Ship', { value: 'Hold', requireReason: true }] }),
            w.step('note', () => { console.log('beside', { n }) }),
         ]);
         if (a.choice !== 'Ship') w.stop('held: ' + a.reason);
         return { n, choice: a.choice };",
    );
    write(&rig, "release", &code);
    let id = start(&rig, "release");
    asks(&rig, &id);
    assert_eq!(rows(&rig.page("workflows"))[0].title, "Release null");
    assert!(answer(&rig, &id, "ship", "Other").is_err() && answer(&rig, &id, "ship", "Hold").is_err());

    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    listen(&rig, &hub);
    take_along(&rig, &hub, &id);
    hub.answer_flow(&id, "ship", Some(("Ship", ""))).unwrap();
    let done = until("the end", || Some(hub.flow(&id).unwrap()).filter(|f| !f.state.live()));
    assert_eq!(done.result, json!({"n": 1, "choice": "Ship"}));
    assert_eq!(done.log, ["beside { n: 1 }"]);

    let held = [
        ("id", id.as_str()),
        ("step", "ship"),
        ("choice", "Hold"),
        ("reason", "Not today"),
    ];
    rig.act("flow.answer", &held).unwrap();
    assert_eq!(stands(&rig, &id, "stopped")["why"], "held: Not today");
    assert!(answer(&rig, &id, "ship", "Ship").is_err());
}

#[test]
fn an_agent_works_in_a_thread_and_hands_in_what_fits() {
    let rig = rig();
    listen(&rig, &rig.hub);
    rig.project(false);
    let code = body(
        "const returns = { type: 'object', required: ['all'], properties: { all: { type: 'array' } } };
         const a = await w.agent('audit', { project: 'repo', brief: 'List them', returns, title: 'Audit' });
         const b = await w.agent('fix', { thread: a.thread, brief: 'Fix ' + a.value.all.join('+') });
         return b.text;",
    );
    write(&rig, "audit", &code);
    let id = start(&rig, "audit");
    let thread = until("the thread", || rig.session.store().snapshot.threads.first().cloned());
    assert_eq!(thread.title, "Audit");
    let sent = until("the prompt", || rig.prompts().pop());
    assert!(
        sent.contains("List them") && sent.contains("call the tool workflow_result"),
        "{sent}"
    );
    let give = |value: Value| rig.hub.take_result(&thread.id, &value);
    assert_eq!(
        give(json!({})).unwrap_err().0,
        "That does not fit: value.all is missing"
    );
    rig.turn(&thread.id, "List them", "I forgot the tool");
    let sent = until("the reminder", || Some(rig.prompts()).filter(|p| p.len() == 2));
    assert!(sent[1].contains("still waits for your result"));
    give(json!({"all": ["a", "b"]})).unwrap();
    rig.turn(&thread.id, &sent[1], "Listed");
    let sent = until("the next prompt", || Some(rig.prompts()).filter(|p| p.len() == 3));
    assert!(sent[2].contains("Fix a+b"), "{sent:?}");
    rig.turn(&thread.id, "Fix a+b", "All fixed");
    assert_eq!(stands(&rig, &id, "done")["result"], "All fixed");
    until("a settled thread", || {
        rig.session.store().thread(&thread.id).filter(|t| t.settled).map(|_| ())
    });
    assert!(give(json!({"all": []})).is_err());
}

#[test]
fn a_run_goes_on_whose_code_ran_when_the_service_stopped() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let gate = rig.dir.path().join("gate");
    let code = format!(
        "import {{ existsSync }} from 'node:fs';
         const later = () => new Promise((go) => setTimeout(go, 20));
         {}",
        body(&format!(
            "while (!existsSync('{}')) await later(); return 'over';",
            gate.display()
        ))
    );
    write(&rig, "slow", &code);
    let id = start(&rig, "slow");
    until("the code", || {
        Some(rig.hub.flow(&id).unwrap()).filter(|f| f.runs && !f.fresh)
    });

    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    listen(&rig, &hub);
    take_along(&rig, &hub, &id);
    std::fs::write(gate, "").unwrap();
    hub.move_flows();
    let done = until("the end", || {
        Some(hub.flow(&id).unwrap()).filter(|f| !f.state.live() && !f.runs)
    });
    assert_eq!(done.result, json!("over"));
}

#[test]
fn a_step_whose_agent_started_just_before_the_service_stopped_starts_no_second_one() {
    let rig = rig();
    listen(&rig, &rig.hub);
    rig.project(false);
    let code = body(
        "const a = await w.agent('look', { project: 'repo', brief: 'Look around' });
         const b = await w.agent('more', { thread: a.thread, brief: 'Look again' });
         return b.text;",
    );
    write(&rig, "look", &code);
    let id = start(&rig, "look");
    let lost = |step: &str, prompt: &str| {
        let works = || works(&rig.hub, &id, step);
        let sent = || sent(&rig, prompt);
        let thread = until("the agent", || works().filter(|_| sent() == 1));
        let forget = rig.hub.with_flow(&id, |f| {
            f.mark(step).unwrap().works = None;
            Ok(())
        });
        forget.unwrap();
        rig.hub.move_flows();
        assert_eq!(until("the same agent", works), thread);
        assert_eq!((sent(), rig.hub.snapshot().threads.len()), (1, 1));
        rig.finish(&thread, prompt, &format!("{prompt} is done"));
    };
    lost("look", "Look around");
    lost("more", "Look again");
    assert_eq!(stands(&rig, &id, "done")["result"], "Look again is done");
}

#[test]
fn a_new_start_finds_the_agent_of_a_step_that_was_not_written_down() {
    let rig = rig();
    listen(&rig, &rig.hub);
    rig.project(false);
    let code = "return (await w.agent('look', { project: 'repo', brief: 'Look around' })).text;";
    write(&rig, "look", &body(code));
    let id = start(&rig, "look");
    let thread = until("the agent", || works(&rig.hub, &id, "look"));
    until("the prompt", || (sent(&rig, "Look around") == 1).then_some(()));
    rig.emit(&thread, json!({"event": "turn", "prompt": "Look around", "agent": []}));
    until("the turn", || {
        let world = rig.hub.world();
        (world.thread(&thread).unwrap().status == Status::Working).then_some(())
    });
    let forget = rig.hub.with_flow(&id, |f| {
        f.mark("look").unwrap().works = None;
        Ok(())
    });
    forget.unwrap();
    let (hub, ..) = serve(&rig.shed, &kept(&rig));
    listen(&rig, &hub);
    take_along(&rig, &hub, &id);
    hub.move_flows();
    assert_eq!(until("the same agent", || works(&hub, &id, "look")), thread);
    rig.emit(&thread, json!({"event": "text", "text": "All seen"}));
    rig.emit(
        &thread,
        json!({"event": "reply", "text": "", "stop_reason": "end_turn"}),
    );
    let done = until("the end", || Some(hub.flow(&id).unwrap()).filter(|f| !f.state.live()));
    assert_eq!((done.result, sent(&rig, "Look around")), (json!("All seen"), 1));
}

#[test]
fn a_paused_run_goes_on_with_the_agent_it_could_not_write_down() {
    let rig = rig();
    listen(&rig, &rig.hub);
    rig.project(false);
    let code = "return (await w.agent('look', { project: 'repo', brief: 'Look around' })).text;";
    write(&rig, "look", &body(code));
    let id = start(&rig, "look");
    let thread = until("the agent", || works(&rig.hub, &id, "look"));
    until("the prompt", || (sent(&rig, "Look around") == 1).then_some(()));
    let broke = rig.hub.with_flow(&id, |f| {
        let mark = f.mark("look").unwrap();
        (mark.works, mark.error) = (None, Some("the disk is full".into()));
        f.pause("the disk is full");
        Ok(())
    });
    broke.unwrap();
    rig.act("flow.resume", &[("id", &id)]).unwrap();
    assert_eq!(until("the same agent", || works(&rig.hub, &id, "look")), thread);
    rig.finish(&thread, "Look around", "All seen");
    assert_eq!(stands(&rig, &id, "done")["result"], "All seen");
    assert_eq!((sent(&rig, "Look around"), rig.hub.snapshot().threads.len()), (1, 1));
}

#[test]
fn a_step_gets_the_answer_to_its_own_message() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let id = idle(&rig);
    let step = |name: &str, brief: &str| {
        let code = format!("return (await w.agent('{name}', {{ thread: '{id}', brief: '{brief}' }})).text;");
        write(&rig, name, &body(&code));
        let run = start(&rig, name);
        until("the prompt", || (sent(&rig, brief) == 1).then_some(()));
        run
    };
    let quiet = step("quiet", "Look here");
    only_tools(&rig, &id, "Look here");
    assert_eq!(stands(&rig, &quiet, "done")["result"], "");
    let busy = step("busy", "Look there");
    rig.emit(&id, json!({"event": "turn", "prompt": "Look there", "agent": []}));
    until("the turn", || {
        (rig.detail(&id).thread.status == Status::Working).then_some(())
    });
    send(&rig, &id, "And the hall", false);
    rig.emit(&id, json!({"event": "text", "text": "Seen"}));
    rig.emit(&id, json!({"event": "reply", "text": "", "stop_reason": "end_turn"}));
    until("the next prompt", || (sent(&rig, "And the hall") == 1).then_some(()));
    rig.turn(&id, "And the hall", "Clean");
    assert_eq!(stands(&rig, &busy, "done")["result"], "Seen");
}

#[test]
fn a_cancelled_run_stops_the_agent_that_was_reminded_of_its_result() {
    let rig = rig();
    listen(&rig, &rig.hub);
    rig.project(false);
    let code = "await w.agent('list', { project: 'repo', brief: 'List them', returns: { type: 'object' } });";
    write(&rig, "list", &body(code));
    let id = start(&rig, "list");
    let thread = until("the agent", || works(&rig.hub, &id, "list"));
    until("the prompt", || (sent(&rig, "List them") == 1).then_some(()));
    rig.turn(&thread, "List them", "I forgot the tool");
    let reminder = "still waits for your result";
    until("the reminder", || (sent(&rig, reminder) == 1).then_some(()));
    let prompt = crate::rig::plain(rig.prompts().last().unwrap());
    rig.emit(&thread, json!({"event": "turn", "prompt": prompt, "agent": []}));
    until("the turn", || {
        let world = rig.hub.world();
        (world.thread(&thread).unwrap().status == Status::Working).then_some(())
    });
    assert!(!cancelled(&rig));
    rig.act("flow.cancel", &[("id", &id)]).unwrap();
    until("the stop", || cancelled(&rig).then_some(()));
}

#[test]
fn a_step_that_waits_behind_other_work_is_taken_back_without_stopping_that() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let id = rig.start(&rig.project(false), false).id;
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.emit(
        &id,
        json!({"event": "turn", "prompt": "Fix the login page", "agent": []}),
    );
    until("the turn", || {
        (rig.detail(&id).thread.status == Status::Working).then_some(())
    });
    let code = |brief: &str| {
        body(&format!(
            "const a = await w.agent('more', {{ thread: '{id}', brief: '{brief}' }}); return a.text;"
        ))
    };
    let queued = || rig.hub.world().live(&id).unwrap().record.queued();
    write(&rig, "first", &code("Look here"));
    let first = start(&rig, "first");
    until("the queue", || (queued() == ["Look here"]).then_some(()));
    rig.act("flow.cancel", &[("id", &first)]).unwrap();
    assert_eq!(queued(), [""; 0]);
    write(&rig, "second", &code("Look there"));
    let second = start(&rig, "second");
    until("the queue", || (queued() == ["Look there"]).then_some(()));
    assert!(rig.hub.take_result(&id, &json!(1)).is_err());
    rig.call(ThreadCall::Unqueue {
        thread: id.clone(),
        index: 0,
    });
    let paused = stands(&rig, &second, "paused");
    assert!(paused["why"].as_str().unwrap().contains("taken back"), "{paused}");
    assert_eq!(rig.hub.world().thread(&id).unwrap().status, Status::Working);
    assert_eq!(rig.prompts().len(), 1);
}

#[test]
fn a_failed_run_goes_on_with_the_mended_file() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let first = "const n = await w.step('one', () => 1);";
    write(&rig, "mend", &body(&format!("{first} throw new Error('Not ready')")));
    let id = start(&rig, "mend");
    let paused = stands(&rig, &id, "paused");
    assert!(paused["why"].as_str().unwrap().contains("Not ready"));
    write(&rig, "mend", &body(&format!("{first} return n + 1")));
    rig.act("flow.resume", &[("id", &id)]).unwrap();
    assert_eq!(stands(&rig, &id, "done")["result"], 2);

    let retry = "export default { retry: [], async run(w) {
        try { await w.step('soft', { retry: false }, () => { throw new Error('soft') }) } catch {}
        await w.step('hard', () => { throw new Error('No disk') }) } };";
    write(&rig, "hard", retry);
    let id = start(&rig, "hard");
    assert_eq!(stands(&rig, &id, "paused")["why"], "hard: Error: No disk");
    write(
        &rig,
        "later",
        &body("await w.step('hard', () => { throw new Error('No disk') })"),
    );
    let id = start(&rig, "later");
    let due = until("the next try", || shown(&rig, &id)["marks"][0]["due"].as_u64());
    assert!(due > 0 && shown(&rig, &id)["state"] == "running");
    rig.act("flow.cancel", &[("id", &id)]).unwrap();
    assert_eq!(shown(&rig, &id)["state"], "cancelled");
}

#[test]
fn runs_wait_for_a_place_and_signals_for_a_listener() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let code = "export default { concurrency: 1, async run(w, given) {
        const said = await w.wait('word', { channel: 'go' });
        const other = await w.invoke('child', 'child', { n: said.n });
        await w.sleep('nap', 0);
        return other } };";
    write(&rig, "parent", code);
    write(
        &rig,
        "child",
        &body("return await w.within('room', { limit: 1 }, () => given.n * 2)"),
    );
    rig.hub.signal("parent", "go", &json!({"n": 4})).unwrap();
    let first = start(&rig, "parent");
    let second = start(&rig, "parent");
    assert_eq!(stands(&rig, &first, "done")["result"], 8);
    stands(&rig, &second, "running");
    rig.hub.signal("parent", "go", &json!({"n": 5})).unwrap();
    assert_eq!(stands(&rig, &second, "done")["result"], 10);
    let once = |key: &str| {
        rig.hub
            .start_flow("child", json!({"n": 1}), Some(key.into()), None)
            .unwrap()
    };
    assert!(once("a") == once("a") && once("a") != once("b"));
}

#[test]
fn a_file_starts_by_the_clock_and_by_a_call_and_cleans_up() {
    let rig = rig();
    listen(&rig, &rig.hub);
    let code = "export default { every: '1 hour', hook: true, takes: { type: 'object' },
        onEnd(w, given, end) { w.store.set('ended', [end.outcome, given]) },
        async run(w, given) { return given.body?.name ?? 'clock' } };";
    write(&rig, "tick", code);
    let now = 4_000_000_000;
    rig.hub.mind_flows(now);
    assert_eq!(rig.hub.flows().len(), 0);
    rig.hub.mind_flows(now + 3_601);
    rig.hub.mind_flows(now + 3_602);
    let runs = rig.hub.flows();
    assert_eq!(runs.len(), 1);
    assert_eq!(stands(&rig, &runs[0].id, "done")["result"], "clock");
    let kept = |rig: &Rig| rig.hub.world().db.get::<Value>("flow-store").unwrap();
    until("the cleanup", || {
        kept(&rig).filter(|s| s["ended"][0] == "done").map(|_| ())
    });

    let key = rig.hub.flow_key("tick").unwrap();
    let call = |key: &str| {
        let call = reqwest::blocking::Client::new().post(format!("{}/hook/{key}", rig.url));
        let call = call.header("x-github-delivery", "d1").json(&json!({"name": "octo"}));
        call.send().unwrap().status().as_u16()
    };
    assert_eq!((call(&key), call(&key), call("other")), (202, 202, 404));
    let run = rig.hub.flows()[0].id.clone();
    assert_eq!(rig.hub.flows().len(), 2);
    assert_eq!(stands(&rig, &run, "done")["result"], "octo");
    rig.act("flow.off", &[]).unwrap();
    assert_eq!(call(&key), 404);
}

#[test]
fn a_broken_file_says_why_and_a_form_asks_for_what_it_takes() {
    let rig = rig();
    listen(&rig, &rig.hub);
    write(&rig, "broken", "export default { run( };");
    let page = rig.page("flow/broken");
    assert!(
        format!("{:?}", page.blocks).contains("SyntaxError"),
        "{:?}",
        page.blocks
    );
    assert!(rig.act("flow.run", &[("name", "broken")]).is_err());
    let takes =
        "{ type: 'object', required: ['name'], properties: { name: { type: 'string' }, count: { type: 'integer' },
        dry: { type: 'boolean', default: true }, kind: { enum: ['a', 'b'] } } }";
    write(
        &rig,
        "form",
        &format!("export default {{ takes: {takes}, run: (w, given) => given }};"),
    );
    let form = rig.page("flow/form").actions[0].clone();
    let keys: Vec<&str> = form.inputs.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys.len(), 4);
    assert!(rig.act("flow.run", &[("name", "form")]).is_err());
    let args = [("name", "form"), ("in:name", "7"), ("in:count", "3"), ("in:kind", "b")];
    let id = rig
        .act("flow.run", &args)
        .unwrap()
        .place
        .unwrap()
        .replace("flowrun/", "");
    let given = json!({"name": "7", "count": 3, "dry": false, "kind": "b"});
    assert_eq!(stands(&rig, &id, "done")["result"], given);
}

#[test]
fn a_terminal_starts_and_answers_a_run() {
    let rig = rig();
    listen(&rig, &rig.hub);
    write(
        &rig,
        "ask",
        &body("return (await w.ask('go', { title: given.title })).choice"),
    );
    let data = rig.dir.path().join("data");
    let port = rig.url.rsplit(':').next().unwrap().to_owned();
    let run = |words: &[&str]| {
        let mut shell = Shell::new(env!("CARGO_BIN_EXE_shed-ui-service"));
        let out = shell
            .args(words)
            .args(["--port", &port, "--data", data.to_str().unwrap()])
            .output();
        let out = out.unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let id = run(&["workflow", "start", "ask", "--input", r#"{"title": "Now?"}"#]);
    asks(&rig, &id);
    assert_eq!(run(&["workflow", "questions"]), format!("{id} go"));
    run(&["workflow", "answer", &id, "go", "Yes"]);
    assert_eq!(stands(&rig, &id, "done")["result"], "Yes");
    assert!(run(&["workflow", "show", &id]).contains("\"result\": \"Yes\""));
    assert!(run(&["workflow", "list"]).contains("(ask, done)"));
    let threads = rig.session.store().snapshot.threads.clone();
    assert!(threads.iter().all(|t| t.status == Status::Idle));
}
