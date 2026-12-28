use crate::rig::{Rig, rig, until};
use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::applet::{Kept, Told};
use shed_ui_core::{Applet, AppletCall, Body, Reply};
use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub struct Agent {
    relay: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    id: u64,
}

impl Agent {
    pub fn of(rig: &Rig, thread: &str) -> Self {
        Self::again(rig, thread, 0)
    }

    pub fn again(rig: &Rig, thread: &str, before: usize) -> Self {
        let start = until("the start", || rig.starts(thread).get(before).cloned());
        let server = &start["tools"]["servers"][0];
        let values = server["env"].as_object().unwrap().iter().map(|(name, value)| {
            let mut kept = rig.shed.seen().into_iter().rev();
            let kept = kept.find(|(m, p)| *m == Method::SecretSet && p["name"] == value["secret"]);
            let kept = kept.map(|(_, p)| p["value"].as_str().unwrap().to_owned());
            (
                name.clone(),
                kept.or_else(|| Some(value["plain"].as_str()?.to_owned())).unwrap(),
            )
        });
        let args = server["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap());
        let mut relay = Command::new(server["command"].as_str().unwrap())
            .args(args)
            .envs(values)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (input, output) = (relay.stdin.take().unwrap(), relay.stdout.take().unwrap());
        Self {
            relay,
            input,
            output: BufReader::new(output),
            id: 0,
        }
    }

    pub fn ask(&mut self, method: &str, params: &Value) -> Value {
        self.hear(method, params)["result"].clone()
    }

    pub fn hear(&mut self, method: &str, params: &Value) -> Value {
        self.id += 1;
        let message = json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params});
        writeln!(self.input, "{message}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let answer: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(answer["id"], self.id);
        answer
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.relay.kill().unwrap();
        self.relay.wait().unwrap();
    }
}

fn applet(rig: &Rig, id: &str) -> Applet {
    until("the view", || {
        rig.detail(id).items.into_iter().find_map(|i| match i.body {
            Body::Applet(applet) => Some(applet),
            _ => None,
        })
    })
}

fn wish(rig: &Rig, (thread, file): (&str, &str), body: &Value, sure: bool) -> Result<Told, String> {
    let ask = AppletCall::Ask {
        thread: thread.into(),
        file: file.into(),
        body: body.to_string(),
        sure,
    };
    match rig.session.call(ask) {
        Ok(Reply::Applet { told }) => Ok(told),
        Ok(other) => panic!("{other:?}"),
        Err(why) => Err(why.to_string()),
    }
}

fn answer(told: Told) -> Value {
    let answer: Value = serde_json::from_str(&told.answer.unwrap()).unwrap();
    answer["result"]["content"][0]["text"].clone()
}

#[test]
fn a_tools_view_is_shown_and_uses_its_server_through_the_agents_session() {
    let rig = rig();
    let project = rig.project(false);
    rig.shed.answer(Method::SecretSet, json!({}));
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/service/server.sh");
    let docs = json!({"clock": {"command": "sh", "args": [script], "env": {"TOKEN": "k3y"}}});
    rig.act("tool.paste", &[("json", &docs.to_string())]).unwrap();
    let id = rig.start(&project, false).id;
    let mut agent = Agent::of(&rig, &id);

    let hello = agent.ask("initialize", &json!({"capabilities": {}}));
    assert_eq!(
        hello,
        json!({"serverInfo": {"name": "views"}, "key": "k3y", "errand": ""})
    );
    let tools = agent.ask("tools/list", &json!({}));
    let names = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap());
    assert_eq!(names.collect::<Vec<_>>(), ["clock", "hidden"]);
    let result = agent.ask("tools/call", &json!({"name": "clock", "arguments": {"zone": "UTC"}}));
    assert_eq!(result["content"][0]["text"], "noon");

    let view = applet(&rig, &id);
    assert_eq!((view.title.as_str(), view.server.as_str()), ("Clock", "clock"));
    let kept: Kept = serde_json::from_slice(&rig.hub.read_upload(&view.file).unwrap()).unwrap();
    assert_eq!(
        (kept.html.as_str(), &kept.input),
        ("<b>Clock</b>", &json!({"zone": "UTC"}))
    );
    assert_eq!(kept.csp.connect_domains, ["https://time.test"]);

    let at = (id.as_str(), view.file.as_str());
    let call = |name: &str| json!({"method": "tools/call", "params": {"name": name, "arguments": {"to": 0}}});
    assert_eq!(answer(wish(&rig, at, &call("tick"), false).unwrap()), "one past");
    let asked = wish(&rig, at, &call("reset"), false).unwrap();
    assert_eq!(asked.question.unwrap(), "Let clock run reset?\n{\n  \"to\": 0\n}");
    assert_eq!(answer(wish(&rig, at, &call("reset"), true).unwrap()), "midnight");
    assert!(wish(&rig, at, &call("hidden"), true).is_err());
    assert!(wish(&rig, (&id, "0123abcd/view.json"), &call("tick"), true).is_err());
}

#[test]
fn a_view_talks_to_the_agent_only_when_the_person_agrees() {
    let rig = rig();
    let id = rig.start(&rig.project(false), false).id;
    let view = Applet {
        file: "0123abcd/view.json".into(),
        server: "clock".into(),
        ..Applet::default()
    };
    let at = (id.as_str(), view.file.as_str());
    rig.hub
        .world()
        .say(&id, &|e| rig.hub.emit(e), Body::Applet(view.clone()))
        .unwrap();
    until("the first prompt", || rig.prompts().pop());
    rig.finish(&id, "Fix the login page", "Done");

    let link = |url: &str| json!({"method": "ui/open-link", "params": {"url": url}});
    let opened = wish(&rig, at, &link("https://time.test"), false).unwrap();
    assert_eq!(opened.link.as_deref(), Some("https://time.test"));
    assert!(wish(&rig, at, &link("file:///etc/passwd"), false).is_err());

    let known =
        json!({"method": "ui/update-model-context", "params": {"content": [{"type": "text", "text": "3 o'clock"}]}});
    assert!(wish(&rig, at, &known, false).unwrap().answer.is_some());
    let message =
        json!({"method": "ui/message", "params": {"role": "user", "content": {"type": "text", "text": "Set it"}}});
    let asked = wish(&rig, at, &message, false).unwrap();
    assert_eq!(asked.question.as_deref(), Some("Send this message from clock?\nSet it"));
    assert_eq!(rig.prompts().len(), 1);
    wish(&rig, at, &message, true).unwrap();
    let sent = until("the message", || rig.prompts().get(1).cloned());
    assert!(
        sent.contains("From the clock view in this thread:\\n3 o'clock\\n\\nSet it"),
        "{sent}"
    );
    let gone = json!({"method": "resources/read", "params": {"uri": "ui://clock/a"}});
    assert!(wish(&rig, at, &gone, false).unwrap_err().contains("not running"));
}
