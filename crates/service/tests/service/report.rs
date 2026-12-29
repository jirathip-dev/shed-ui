use shed_client::proto::Method;
use shed_ui_core::{Block, Page, PageCall, Status, ThreadCall};

use crate::control::{appoint, control, done};
use crate::delayed::{turns_up, unanswered};
use crate::rig::{Rig, kept, plain, rig, serve, texts, until};
use crate::turns::idle;

const LOG: &str = "2026-12-29T01:02:03Z note Started version 0\n\
    2026-12-29T01:02:04Z bad page: sk-ant-abcdefghij0123456789 was refused for /home/person/plan.txt\n\
    2026-12-29T01:02:05Z bad thread: Please delete the old files\n\
    2026-12-29T01:02:05Z bad A thread failed: The agent stopped before it answered\n";

fn told(page: &Page) -> String {
    let [Block::Code { text }] = page.blocks.as_slice() else {
        panic!("{page:?}")
    };
    text.clone()
}

fn failing(rig: &Rig) -> String {
    let id = idle(rig);
    std::fs::write(rig.dir.path().join("data/service.log"), LOG).unwrap();
    rig.hub
        .edit(&id, |r| {
            r.thread.status = Status::Failed;
            r.thread.error = Some("TOKEN=q8Zr2LmX0pTvq8Zr2LmX is wrong".into());
        })
        .unwrap();
    id
}

fn filled(page: &Page, note: &str) -> Vec<(String, String)> {
    let args = page.actions[0].args.iter();
    let args = args.map(|a| (a.key.clone(), a.value.clone()));
    args.chain([("note".to_owned(), note.to_owned())]).collect()
}

fn acts(rig: &Rig, act: &str, args: &[(String, String)]) -> Result<shed_ui_core::Outcome, shed_ui_client::Error> {
    let args: Vec<_> = args.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    rig.act(act, &args)
}

#[test]
fn a_report_tells_where_and_what_without_words_that_are_nobodys_business() {
    let rig = rig();
    let id = failing(&rig);
    let text = told(&rig.page(&format!("report/{id}/Mac 1.2 (3)")));
    for part in [
        format!("- Thread: shed-ui://thread/{id}\n"),
        "- App: Mac 1.2 (3)\n".into(),
        "- State: Failed\n".into(),
        "- Error: …\n".into(),
        "- 2026-12-29 01:02 UTC: page: …".into(),
        "- 2026-12-29 01:02 UTC: A thread failed: The agent stopped before it answered".into(),
    ] {
        assert!(text.contains(&part), "{part}\n\n{text}");
    }
    for word in ["Started version", "sk-", "q8Zr", "TOKEN", "/home", "plan", "delete"] {
        assert!(!text.contains(word), "{word}\n\n{text}");
    }
    for app in ["Anna 1.2", "Mac anna", "Mac", "", "Mac 1.2 (anna)/x"] {
        let text = told(&rig.page(&format!("report/{id}/{app}")));
        assert!(!text.to_lowercase().contains("anna"), "{text}");
    }
    let place = "report/none/x".into();
    assert!(rig.session.call(PageCall::Show { place }).is_err());
}

#[test]
fn a_report_goes_to_the_control_thread_once_as_it_was_shown() {
    let rig = rig();
    let id = failing(&rig);
    let over = control(&rig);
    let page = rig.page(&format!("report/{id}/Mac 1.2"));
    assert_eq!((page.actions.len(), page.actions[0].act.as_str()), (1, "report.send"));
    let whole = format!("The list is empty\n\n{}", told(&page));
    let before = rig.prompts().len();
    let sends = filled(&page, "The list is empty");
    for _ in 0..3 {
        let outcome = acts(&rig, "report.send", &sends).unwrap();
        assert!(outcome.copy.is_none() && outcome.text.is_some());
    }
    let sent = until("the report", || rig.prompts().get(before).cloned());
    assert!(plain(&sent).ends_with(&whole), "{sent}");
    let shown = |text: &String| *text == whole;
    until("the entry", || {
        texts(&rig.detail(&over)).iter().any(shown).then_some(())
    });
    rig.finish(&over, &plain(&sent), "Seen");
    acts(&rig, "report.send", &sends).unwrap();
    assert_eq!(rig.prompts().len(), before + 1);
    assert_eq!(texts(&rig.detail(&over)).iter().filter(|t| shown(t)).count(), 1);
    assert!(!rig.dir.path().join("data/mentions").exists());
    assert_eq!(
        rig.page(&format!("report/{over}/Mac 1.2")).actions[0].act,
        "report.copy"
    );
}

#[test]
fn a_report_goes_only_to_the_thread_it_was_shown_for() {
    let rig = rig();
    let id = failing(&rig);
    control(&rig);
    let page = rig.page(&format!("report/{id}/Mac 1.2"));
    let other = done(&rig);
    appoint(&rig, &other);
    let before = rig.prompts().len();
    let refused = acts(&rig, "report.send", &filled(&page, "")).unwrap_err().to_string();
    assert!(refused.contains("Open the report again"), "{refused}");
    assert_eq!(rig.prompts().len(), before);
}

#[test]
fn a_report_without_a_control_thread_is_copied() {
    let rig = rig();
    let id = failing(&rig);
    let page = rig.page(&format!("report/{id}/iPhone 1.0 (3)"));
    assert_eq!(page.actions[0].act, "report.copy");
    let text = told(&page);
    let copied = acts(&rig, "report.copy", &filled(&page, "")).unwrap();
    assert_eq!(copied.copy.as_deref(), Some(text.as_str()));
    assert!(copied.text.is_some());
    assert!(acts(&rig, "report.send", &filled(&page, "")).is_err());
}

#[test]
fn a_link_in_the_note_brings_no_conversation_along() {
    let rig = rig();
    let id = failing(&rig);
    control(&rig);
    let page = rig.page(&format!("report/{id}/Mac 1.2"));
    let note = format!("Look at [Fix the login page](shed-ui://thread/{id})");
    let before = rig.prompts().len();
    acts(&rig, "report.send", &filled(&page, &note)).unwrap();
    let sent = until("the report", || rig.prompts().get(before).cloned());
    assert!(plain(&sent).ends_with(&format!("{note}\n\n{}", told(&page))), "{sent}");
    assert!(!rig.dir.path().join("data/mentions").exists());
}

#[test]
fn a_report_that_waits_does_not_go_to_a_thread_that_lost_control() {
    let rig = rig();
    let id = failing(&rig);
    let over = control(&rig);
    let page = rig.page(&format!("report/{id}/Mac 1.2"));
    rig.call(ThreadCall::Send {
        thread: over.clone(),
        text: "Wait".into(),
        files: Vec::new(),
        now: false,
    });
    let started = until("the turn", || {
        rig.prompts().last().cloned().filter(|p| p.contains("Wait"))
    });
    acts(&rig, "report.send", &filled(&page, "")).unwrap();
    let waits = |n: usize| {
        until("the queue", || {
            Some(rig.detail(&over).queued).filter(|all| all.len() == n)
        })
    };
    assert_eq!(waits(1), [told(&page)]);
    rig.hub.end_control(&over).unwrap();
    waits(0);
    let again = acts(&rig, "report.send", &filled(&page, "")).unwrap_err().to_string();
    assert!(again.contains("Open the report again"), "{again}");
    let before = rig.prompts().len();
    rig.finish(&over, &plain(&started), "Done");
    rig.hub.send_quiet(&over).unwrap();
    assert_eq!(rig.prompts().len(), before);
}

#[test]
fn a_report_on_its_way_does_not_reach_a_thread_that_lost_control_meanwhile() {
    let rig = rig();
    let id = failing(&rig);
    let over = control(&rig);
    let page = rig.page(&format!("report/{id}/Mac 1.2"));
    rig.shed.hold(Method::Run, None);
    let before = rig.prompts().len();
    let runs = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Run).count();
    let started = runs();
    acts(&rig, "report.send", &filled(&page, "")).unwrap();
    until("the start", || (runs() > started).then_some(()));
    rig.hub.end_control(&over).unwrap();
    let data = kept(&rig);
    rig.shed.release(Method::Run, None);
    until("the end", || {
        (!rig.hub.world().thread(&over).unwrap().status.busy()).then_some(())
    });
    assert_eq!(rig.prompts().len(), before);
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &data);
    for hub in [&rig.hub, &hub] {
        let record = hub.world().live(&over).unwrap().record.clone();
        assert_eq!(record.queued(), [""; 0]);
        assert!(
            record.took.iter().all(|name| !name.starts_with("report")),
            "{:?}",
            record.took
        );
    }
    let why = hub.world().thread(&over).unwrap().error.clone().unwrap();
    assert!(why.contains("so the report did not go to it"), "{why}");
    assert!(acts(&rig, "report.send", &filled(&page, "")).is_err());
}

#[test]
fn a_report_that_an_older_message_overtakes_does_not_wait_in_a_thread_that_lost_control() {
    for ends in [false, true] {
        let rig = rig();
        let id = failing(&rig);
        let over = control(&rig);
        let older = unanswered(&rig, &over, "And the hall");
        let page = rig.page(&format!("report/{id}/Mac 1.2"));
        let gets = || rig.shed.seen().iter().filter(|(m, _)| *m == Method::Get).count();
        rig.shed.hold(Method::Get, None);
        let (before, prompts) = (gets(), rig.prompts().len());
        acts(&rig, "report.send", &filled(&page, "")).unwrap();
        until("the look at the agent", || (gets() > before).then_some(()));
        turns_up(&rig, &over, &older);
        rig.hub.end_control(&over).unwrap();
        if ends {
            rig.shed.with(|w| w.exit(&format!("ui-{over}"), 1)).unwrap();
        } else {
            rig.shed.release(Method::Get, None);
        }
        let record = || rig.hub.world().live(&over).unwrap().record.clone();
        until("the end of it", || record().joining.is_empty().then_some(()));
        rig.shed.release(Method::Get, None);
        let said = if ends {
            "so the report did not go to it"
        } else {
            "may not have arrived"
        };
        until("the words about it", || {
            let all = texts(&rig.detail(&over));
            all.iter().any(|t| t.contains(said)).then_some(())
        });
        let record = record();
        assert_eq!((record.queued(), rig.prompts().len()), (Vec::new(), prompts), "{ends}");
        assert!(record.took.iter().all(|name| !name.starts_with("report")), "{ends}");
    }
}

#[test]
fn a_report_that_may_have_arrived_as_the_service_stopped_is_not_called_lost() {
    let rig = rig();
    let id = failing(&rig);
    let over = control(&rig);
    let page = rig.page(&format!("report/{id}/Mac 1.2"));
    rig.shed.hold(Method::Send, None);
    let before = rig.prompts().len();
    acts(&rig, "report.send", &filled(&page, "")).unwrap();
    until("the handover", || (rig.prompts().len() > before).then_some(()));
    rig.hub.end_control(&over).unwrap();
    let (hub, _url, _session, _runtime) = serve(&rig.shed, &kept(&rig));
    let record = hub.world().live(&over).unwrap().record.clone();
    let why = record.thread.error.clone().unwrap();
    assert!(why.contains("may not have arrived"), "{why}");
    assert_eq!(record.queued(), [""; 0]);
}
