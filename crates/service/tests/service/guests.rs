use crate::rig::{Rig, kept, rig, rows, serve, texts, until};
use reqwest::StatusCode;
use reqwest::blocking::{Client, Response};
use serde_json::{Value, json};
use shed_client::proto::Method;
use shed_ui_core::{Block, Detail, Page, Reply, ThreadCall};
use std::io::{BufRead as _, BufReader};

struct Guest {
    web: Client,
    at: String,
    token: String,
    seat: String,
}

fn web() -> Client {
    Client::builder().no_proxy().build().unwrap()
}

fn link(page: &Page) -> Option<String> {
    page.blocks.iter().find_map(|b| match b {
        Block::Code { text } if text.starts_with("http") => Some(text.clone()),
        _ => None,
    })
}

fn shared(rig: &Rig) -> (String, Guest) {
    rig.act("guest.set", &[("on", "true"), ("address", "")]).unwrap();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    rig.turn(&id, "Fix the login page", "Done with **that**");
    until("the prompt", || (rig.prompts().len() == 1).then_some(()));
    rig.act("guest.share", &[("thread", &id)]).unwrap();
    let guest = invited(rig, &id);
    (id, guest)
}

fn invited(rig: &Rig, thread: &str) -> Guest {
    let link = link(&rig.page(&format!("guest/{thread}"))).unwrap();
    let (at, token) = link.split_once('#').unwrap();
    assert!(at.starts_with(&rig.url), "{at}");
    Guest {
        web: web(),
        at: at.to_owned(),
        token: token.to_owned(),
        seat: String::new(),
    }
}

impl Guest {
    fn knock(&self) -> Response {
        let ask = self.web.post(format!("{}/enter", self.at)).header("cookie", &self.seat);
        ask.body(self.token.clone()).send().unwrap()
    }

    fn enter(mut self) -> Self {
        let answer = self.knock();
        assert_eq!(answer.status(), StatusCode::NO_CONTENT);
        let set = answer.headers()["set-cookie"].to_str().unwrap().to_owned();
        assert!(set.contains("HttpOnly") && set.contains("SameSite=Strict"), "{set}");
        set.split(';').next().unwrap().clone_into(&mut self.seat);
        self
    }

    fn get(&self, path: &str) -> Response {
        let ask = self.web.get(format!("{}/{path}", self.at));
        ask.header("cookie", &self.seat).send().unwrap()
    }

    fn sight(&self) -> Value {
        let mut lines = BufReader::new(self.get("events")).lines();
        let line = lines.find_map(|l| l.unwrap().strip_prefix("data:").map(str::to_owned));
        serde_json::from_str(line.unwrap().trim()).unwrap()
    }

    fn say(&self, text: &str, files: &[(&str, &[u8])]) -> Response {
        let named = files
            .iter()
            .map(|(name, bytes)| json!({"name": name, "size": bytes.len()}));
        let head = json!({"text": text, "files": named.collect::<Vec<_>>()});
        let mut body = format!("{head}\n").into_bytes();
        for (_, bytes) in files {
            body.extend_from_slice(bytes);
        }
        let ask = self.web.post(format!("{}/say", self.at)).header("cookie", &self.seat);
        ask.body(body).send().unwrap()
    }
}

fn stood(rig: &Rig, thread: &str, waiting: Option<u32>) -> Detail {
    until("the thread", || {
        let detail = rig.detail(thread);
        let card = detail.approval.is_some() == waiting.is_some_and(|n| n > 0);
        (detail.thread.guest == waiting && card).then_some(detail)
    })
}

fn answer(rig: &Rig, thread: &str, choice: &str) -> Reply {
    let card = until("the card", || rig.detail(thread).approval);
    assert_eq!(card.tool, "A guest wrote");
    rig.call(ThreadCall::Answer {
        thread: thread.into(),
        approval: card.id,
        choice: choice.into(),
    })
}

#[test]
fn a_guest_reads_one_thread_and_what_they_write_waits_for_the_person() {
    let rig = rig();
    rig.shed.answer(Method::Upload, json!({"handle": "0-a.txt", "size": 5}));
    let (id, guest) = shared(&rig);
    let guest = guest.enter();
    let sight = guest.sight();
    let html = sight["items"].to_string();
    assert!(
        html.contains("Fix the login page") && html.contains("<strong>that</strong>"),
        "{html}"
    );
    stood(&rig, &id, Some(0));
    assert_eq!(link(&rig.page(&format!("guest/{id}"))), None);

    let before = rig.prompts().len();
    assert_eq!(
        guest.say("Also the logout", &[("a.txt", b"notes")]).status(),
        StatusCode::NO_CONTENT
    );
    let detail = stood(&rig, &id, Some(1));
    assert!(detail.thread.unread);
    assert!(
        detail
            .approval
            .unwrap()
            .detail
            .contains("Also the logout\n\nFiles: a.txt")
    );
    assert_eq!(rig.prompts().len(), before);
    assert_eq!(
        guest.sight()["sent"][0]["text"].as_str().unwrap().lines().next(),
        Some("Also the logout")
    );

    let card = rig.detail(&id).approval.unwrap().id;
    let Reply::Outcome { outcome } = answer(&rig, &id, "look") else {
        panic!()
    };
    let page = rig.page(&outcome.place.unwrap());
    let file = rows(&page).iter().find(|r| r.title == "a.txt").unwrap().place.clone();
    assert_eq!(rig.page(&file.unwrap()).blocks, [Block::Code { text: "notes".into() }]);

    answer(&rig, &id, "send");
    let again = [("thread", id.as_str()), ("letter", &card), ("choice", "send")];
    assert!(rig.act("guest.answer", &again).is_err());
    until("the prompt", || (rig.prompts().len() == before + 1).then_some(()));
    stood(&rig, &id, Some(0));
}

#[test]
fn a_dismissed_message_is_gone_and_reaches_no_agent() {
    let rig = rig();
    let (id, guest) = shared(&rig);
    let guest = guest.enter();
    let before = rig.prompts().len();
    guest.say("Delete everything", &[("a.txt", b"notes")]);
    answer(&rig, &id, "dismiss");
    let detail = stood(&rig, &id, Some(0));
    assert!(!texts(&detail).contains(&"Delete everything".into()));
    assert_eq!(rig.prompts().len(), before);
    let uploads = std::fs::read_dir(rig.dir.path().join("data/uploads")).unwrap();
    assert_eq!(uploads.count(), 0);
}

#[test]
fn a_link_opens_in_one_browser_until_it_ends() {
    let rig = rig();
    let (id, guest) = shared(&rig);
    assert_eq!(guest.get("events").status(), StatusCode::FORBIDDEN);
    let wrong = Guest {
        web: web(),
        at: guest.at.clone(),
        token: "0".repeat(64),
        seat: String::new(),
    };
    assert_eq!(wrong.knock().status(), StatusCode::FORBIDDEN);
    let second = invited(&rig, &id);
    let guest = guest.enter();
    assert_eq!(guest.knock().status(), StatusCode::NO_CONTENT);
    assert!(second.knock().text().unwrap().contains("another browser"));
    assert_eq!(second.say("Hi", &[]).status(), StatusCode::UNPROCESSABLE_ENTITY);

    rig.act("guest.set", &[("on", "false")]).unwrap();
    assert_eq!(guest.get("events").status(), StatusCode::FORBIDDEN);
    rig.act("guest.set", &[("on", "true")]).unwrap();
    assert_eq!(guest.get("events").status(), StatusCode::OK);

    guest.say("Wait", &[]);
    rig.act("guest.share", &[("thread", &id)]).unwrap();
    assert_eq!(guest.get("events").status(), StatusCode::FORBIDDEN);
    stood(&rig, &id, Some(0));
    let guest = invited(&rig, &id).enter();
    rig.call(ThreadCall::Archive {
        thread: id.clone(),
        archived: true,
    });
    assert_eq!(guest.get("events").status(), StatusCode::FORBIDDEN);
    stood(&rig, &id, None);
}

#[test]
fn a_link_ends_after_a_day() {
    let rig = rig();
    let (id, guest) = shared(&rig);
    let guest = guest.enter();
    let until = guest.sight()["until"].as_u64().unwrap();
    rig.hub.mind_shares(until - 1);
    stood(&rig, &id, Some(0));
    rig.hub.mind_shares(until);
    stood(&rig, &id, None);
    assert_eq!(guest.get("events").status(), StatusCode::FORBIDDEN);
}

#[test]
fn a_guest_sends_only_so_much_and_reads_only_files_of_the_thread() {
    let rig = rig();
    let (id, guest) = shared(&rig);
    let guest = guest.enter();
    let big = vec![0; (10 << 20) + 1];
    let many: Vec<(&str, &[u8])> = vec![("a", b"a"); 5];
    for refused in [
        guest.say(" ", &[]),
        guest.say("x", &many),
        guest.say("x", &[("b", &big)]),
    ] {
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    let whole = vec![0; 10 << 20];
    assert_eq!(guest.say("1", &[("b", &whole)]).status(), StatusCode::NO_CONTENT);
    assert_eq!(guest.say("2", &[("b", &whole)]).status(), StatusCode::NO_CONTENT);
    assert_eq!(
        guest.say("3", &[("b", b"c")]).status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    stood(&rig, &id, Some(2));
    for other in ["file/1/0", "file/999/0", "../api/v1/snapshot"] {
        assert!(!guest.get(other).status().is_success(), "{other}");
    }
}

#[test]
fn a_message_still_waits_after_a_restart() {
    let rig = rig();
    let (id, guest) = shared(&rig);
    guest.enter().say("Later", &[]);
    let (hub, _, session, _runtime) = serve(&rig.shed, &kept(&rig));
    let card = until("the card", || {
        let Ok(Reply::Detail { detail }) = session.call(ThreadCall::Open { thread: id.clone() }) else {
            return None;
        };
        detail.approval
    });
    assert_eq!(card.detail, "Later");
    drop(hub);
}
