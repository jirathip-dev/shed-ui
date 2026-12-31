use crate::rig::{rig, until};
use serde_json::json;
use shed_client::proto::Method;
use shed_ui_client::Contents;
use shed_ui_core::call::StartThread;
use shed_ui_core::{Body, Reply, ThreadCall};
use std::sync::Mutex;

#[test]
fn an_attachment_reaches_the_agent_whole_and_its_name_stays_in_the_thread() {
    let rig = rig();
    let project = rig.project(false);
    let saved: &'static Mutex<Vec<u8>> = Box::leak(Box::default());
    rig.shed.handle(Method::Upload, |_, p| {
        let mut saved = saved.lock().unwrap();
        let data = p["data"].as_array().unwrap().iter();
        assert_eq!(p["offset"], json!(saved.len()));
        saved.extend(data.map(|b| u8::try_from(b.as_u64().unwrap()).unwrap()));
        Ok(json!({"handle": "0-notes.txt", "size": saved.len()}))
    });
    let bytes: Vec<u8> = (0..300_000_u32).map(|n| n.to_le_bytes()[0]).collect();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let upload = runtime
        .block_on(rig.session.upload("notes 1.txt", bytes.clone()))
        .unwrap();
    assert!(runtime.block_on(rig.session.download(&upload)).unwrap() == bytes);
    let place = rig.dir.path().join("film.mov");
    std::fs::write(&place, &bytes).unwrap();
    let film = Contents::At(place.clone());
    let film = runtime.block_on(rig.session.upload("film.mov", film)).unwrap();
    assert!(runtime.block_on(rig.session.download(&film)).unwrap() == bytes);
    std::fs::remove_file(&place).unwrap();
    let gone = runtime.block_on(rig.session.upload("film.mov", Contents::At(place)));
    assert!(gone.unwrap_err().to_string().contains("cannot be read"));
    assert!(runtime.block_on(rig.session.download("0123abcd/none.txt")).is_err());
    let start = StartThread {
        project: Some(project.id),
        agent: "claude-acp".into(),
        files: vec![upload],
        ..StartThread::default()
    };
    let Reply::Thread { thread } = rig.call(ThreadCall::Start(start)) else {
        panic!()
    };
    until("the prompt", || rig.prompts().first().cloned());
    assert!(*saved.lock().unwrap() == bytes);
    let sent = rig
        .shed
        .seen()
        .into_iter()
        .rfind(|(m, _)| *m == Method::Send)
        .unwrap()
        .1;
    assert_eq!(sent["attachments"], json!(["0-notes.txt"]));
    rig.call(ThreadCall::Open {
        thread: thread.id.clone(),
    });
    let items = rig.detail(&thread.id).items;
    assert!(
        matches!(&items[0].body, Body::User { files, .. } if files.len() == 1 && files[0].ends_with("/notes 1.txt"))
    );
}
