use serde_json::{Value, json};
use shed_client::proto::{ErrorCode, Method};
use shed_ui_core::{Access, Cloud, Reply, Stage, Status, ThreadCall};
use shed_ui_service::now;

use crate::answers::{ends, given, goes_after};
use crate::computers::link;
use crate::control::control;
use crate::late::{handed, is};
use crate::laters::{ask, away, change, made};
use crate::leaving::{both, done};
use crate::outside::{call, enter};
use crate::over::{begins, exits, queued, says, tell};
use crate::own::Agent;
use crate::queue::{send, working};
use crate::rig::{Rig, kept, plain, rig, serve, takes_all, texts, until};

const NEWS: &str = "News of the agents that work for you";
const SOON: u64 = 10;
const TOGETHER: u64 = 16;
const MINUTE: u64 = 61;

struct Crew {
    rig: Rig,
    id: String,
    agent: Agent,
}

fn cancelled() -> Value {
    json!({"event": "reply", "text": "", "stop_reason": "cancelled"})
}

fn crew() -> Crew {
    let rig = rig();
    let id = working(&rig);
    let agent = Agent::of(&rig, &id);
    Crew { rig, id, agent }
}

impl Crew {
    fn hands(&self, work: &str) -> String {
        let ask = json!({"prompt": work, "title": work, "wait": false});
        let (fine, said) = self.agent.call("delegate", &ask);
        assert!(fine && said.contains("You are told here when it is done"), "{said}");
        let helper = said.rsplit(' ').next().unwrap().to_owned();
        handed(&self.rig, &helper, work);
        begins(&self.rig, &helper, work);
        helper
    }

    fn done(&self, work: &str) -> String {
        let helper = self.hands(work);
        ends(&self.rig, &helper);
        is(&self.rig, &helper, Status::Idle);
        helper
    }

    fn ages(&self, helper: &str) {
        let back = Some(now() - TOGETHER);
        self.rig.hub.edit(helper, |r| r.thread.stood = back).unwrap();
    }

    fn rests(&self) {
        ends(&self.rig, &self.id);
        is(&self.rig, &self.id, Status::Idle);
    }

    fn stops(&self) {
        self.rig.hub.stop(&self.id).unwrap();
        tell(&self.rig, &self.id, cancelled());
        is(&self.rig, &self.id, Status::Idle);
    }

    fn news(&self) -> Vec<String> {
        let all = self.rig.told(&self.id).into_iter().map(|p| plain(&p));
        all.filter(|p| p.contains(NEWS)).collect()
    }

    fn told(&self, secs: u64) -> usize {
        let before = self.news().len();
        let status = || self.rig.hub.world().thread(&self.id).unwrap().status;
        let was = status();
        self.rig.hub.tell_of_helpers(now() + secs);
        if was == Status::Idle && status().busy() {
            until("the news", || (self.news().len() > before).then_some(()));
        }
        self.news().len()
    }

    fn hears(&self, count: usize) -> String {
        let news = until("the news", || self.news().get(count - 1).cloned());
        self.rig.finish(&self.id, &news, "Fine");
        news
    }

    fn asks(&self, helper: &str) {
        self.rig
            .hub
            .edit(helper, |r| r.thread.status = Status::Approval)
            .unwrap();
    }
}

#[test]
fn a_helper_that_is_done_fails_or_needs_the_person_wakes_a_resting_thread_once() {
    for (how, early, late) in [
        ("is done. Read its answer", SOON, TOGETHER),
        ("failed. Read why", SOON, TOGETHER),
        ("needs the person", TOGETHER, MINUTE),
    ] {
        let crew = crew();
        let helper = crew.hands("Find the slow test");
        crew.rests();
        match how.split(' ').next() {
            Some("is") => ends(&crew.rig, &helper),
            Some("failed.") => exits(&crew.rig, &helper, 1),
            _ => crew.asks(&helper),
        }
        until("the state", || {
            let status = crew.rig.hub.world().thread(&helper).unwrap().status;
            (status != Status::Working).then_some(())
        });
        assert_eq!((crew.told(early), crew.told(late)), (0, 1), "{how}");
        let news = crew.hears(1);
        let line = format!("- \u{201c}Find the slow test\u{201d} {how}");
        assert!(news.contains(&line) && news.contains(&helper), "{news}");
        assert_eq!(crew.told(MINUTE), 1, "{how}");
        assert_eq!(crew.rig.hub.world().thread(&crew.id).unwrap().status, Status::Idle);
    }
}

#[test]
fn helpers_that_end_during_a_turn_come_in_one_message_after_it() {
    let crew = crew();
    let (one, two) = (crew.done("Find the slow test"), crew.done("Draw the icons"));
    assert_eq!(crew.told(MINUTE), 0);
    assert_eq!(queued(&crew.rig, &crew.id), [""; 0]);
    crew.rests();
    assert_eq!((crew.told(SOON), crew.told(TOGETHER)), (0, 1));
    let news = crew.hears(1);
    assert!(news.contains(&one) && news.contains(&two), "{news}");
    assert_eq!(crew.told(MINUTE), 1);

    let again = self::crew();
    let helper = again.done("Find the slow test");
    again.ages(&helper);
    ends(&again.rig, &again.id);
    again.hears(1);
    assert_eq!(again.told(MINUTE), 1);
}

#[test]
fn an_answer_that_was_waited_for_or_read_is_not_told() {
    let crew = crew();
    let ask = json!({"prompt": "Find the slow test"});
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| crew.agent.call("delegate", &ask));
        let helper = until("the helper", || {
            crew.rig.hub.tasks(&crew.id).first().map(|t| t.id.clone())
        });
        handed(&crew.rig, &helper, "Find the slow test");
        crew.rig.turn(&helper, "Find the slow test", "It is the login test");
        let (fine, said) = waiting.join().unwrap();
        assert!(fine && said.contains("It is the login test"), "{said}");
    });
    let read = crew.done("Draw the icons");
    assert!(crew.agent.call("thread_read", &json!({"thread": read})).0);
    crew.rests();
    assert_eq!(crew.told(MINUTE), 0);
}

#[test]
fn a_helper_that_its_own_agent_stops_is_not_told_but_one_that_the_person_stops_is() {
    let crew = crew();
    let own = crew.hands("Find the slow test");
    assert!(crew.agent.call("thread_stop", &json!({"thread": own})).0);
    tell(&crew.rig, &own, cancelled());
    let other = crew.hands("Draw the icons");
    crew.rig.hub.stop(&other).unwrap();
    tell(&crew.rig, &other, cancelled());
    crew.rests();
    crew.told(TOGETHER);
    let news = crew.hears(1);
    assert!(news.contains("\u{201c}Draw the icons\u{201d} was stopped"), "{news}");
    assert!(!news.contains(&own), "{news}");
}

#[test]
fn after_a_stop_nothing_is_told_until_the_person_goes_on() {
    let crew = crew();
    let before = crew.done("Find the slow test");
    let (stopped, late) = (crew.hands("Draw the icons"), crew.hands("Write the notes"));
    crew.rig.hub.stop(&crew.id).unwrap();
    tell(&crew.rig, &stopped, cancelled());
    ends(&crew.rig, &late);
    tell(&crew.rig, &crew.id, cancelled());
    is(&crew.rig, &crew.id, Status::Idle);
    assert_eq!(crew.told(MINUTE), 0);
    crew.rig.hub.send_itself(&crew.id, "From a task").unwrap();
    goes_after(&crew.rig, &crew.id, "From a task");
    is(&crew.rig, &crew.id, Status::Idle);
    assert_eq!(crew.told(MINUTE), 0, "a turn that starts by itself takes no hold away");
    let (again, ..) = serve(&crew.rig.shed, &kept(&crew.rig));
    again.tell_of_helpers(now() + MINUTE);
    assert_eq!(again.world().thread(&crew.id).unwrap().status, Status::Idle);
    send(&crew.rig, &crew.id, "Go on then", false);
    goes_after(&crew.rig, &crew.id, "Go on then");
    is(&crew.rig, &crew.id, Status::Idle);
    crew.told(TOGETHER);
    let news = crew.hears(1);
    assert!(news.contains(&before) && !news.contains(&stopped), "{news}");
    assert_eq!(crew.told(MINUTE), 1);
}

#[test]
fn a_restart_loses_no_news_and_tells_none_twice() {
    let crew = crew();
    crew.done("Find the slow test");
    let late = crew.hands("Draw the icons");
    crew.rests();
    let data = kept(&crew.rig);
    ends(&crew.rig, &late);
    let (again, ..) = serve(&crew.rig.shed, &data);
    until("the end", || {
        (again.world().thread(&late).unwrap().status == Status::Idle).then_some(())
    });
    again.tell_of_helpers(now() + TOGETHER);
    let news = until("the news", || crew.news().first().cloned());
    assert!(
        news.contains("Find the slow test") && news.contains("Draw the icons"),
        "{news}"
    );

    let crew = self::crew();
    crew.done("Find the slow test");
    crew.rests();
    assert_eq!(crew.told(TOGETHER), 1);
    crew.hears(1);
    let (again, ..) = serve(&crew.rig.shed, &kept(&crew.rig));
    again.tell_of_helpers(now() + MINUTE);
    again.send_left();
    assert_eq!(again.world().thread(&crew.id).unwrap().status, Status::Idle);
    assert_eq!(crew.news().len(), 1);
}

#[test]
fn the_person_goes_first_and_a_waiting_message_goes_between_two_pieces_of_news() {
    let crew = crew();
    let app = enter(&crew.rig, "full");
    let writes = |text: &str| {
        let ask = json!({"thread": crew.id, "text": text});
        call(&crew.rig, &app, "thread_send", &ask).unwrap();
    };
    let goes = |text: &str| {
        ends(&crew.rig, &crew.id);
        until(text, || (given(&crew.rig, text) == 1).then_some(()));
        begins(&crew.rig, &crew.id, text);
    };
    writes("First of an app");
    send(&crew.rig, &crew.id, "From the person", false);
    writes("Second of an app");
    crew.ages(&crew.done("Find the slow test"));
    goes("First of an app");
    goes("From the person");
    assert_eq!((crew.news().len(), given(&crew.rig, "Second of an app")), (0, 0));
    ends(&crew.rig, &crew.id);
    let news = until("the news", || crew.news().first().cloned());
    begins(&crew.rig, &crew.id, &news);
    crew.ages(&crew.done("Draw the icons"));
    goes("Second of an app");
    assert_eq!(crew.news().len(), 1);
    ends(&crew.rig, &crew.id);
    crew.hears(2);
}

#[test]
fn the_control_thread_hears_of_its_own_helpers() {
    let rig = rig();
    let id = control(&rig);
    let agent = Agent::of(&rig, &id);
    send(&rig, &id, "Look around", false);
    until("the prompt", || (given(&rig, "Look around") == 1).then_some(()));
    let prompt = plain(rig.told(&id).last().unwrap());
    begins(&rig, &id, &prompt);
    let crew = Crew { rig, id, agent };
    let helper = crew.hands("Find the slow test");
    crew.rests();
    exits(&crew.rig, &helper, 1);
    is(&crew.rig, &helper, Status::Failed);
    assert_eq!(crew.told(TOGETHER), 1);
    let news = crew.hears(1);
    assert!(news.contains("failed. Read why"), "{news}");
    crew.rig.hub.mind_control(now() + 9_000);
    assert_eq!(given(&crew.rig, "News of the threads:"), 0);
}

#[test]
fn the_thirty_first_turn_in_a_row_waits_for_a_message() {
    let crew = crew();
    let helper = crew.done("Find the slow test");
    crew.rests();
    crew.rig.hub.edit(&crew.id, |r| r.ties.woken = 29).unwrap();
    assert_eq!(crew.told(TOGETHER), 1);
    crew.hears(1);
    let more = json!({"thread": helper, "text": "Now fix it"});
    assert!(crew.agent.call("thread_send", &more).0);
    until("the work", || (given(&crew.rig, "Now fix it") == 1).then_some(()));
    begins(&crew.rig, &helper, "Now fix it");
    ends(&crew.rig, &helper);
    assert_eq!((crew.told(TOGETHER), crew.told(MINUTE)), (1, 1));
    assert_eq!(says(&crew.rig, &crew.id, "30 times in a row"), 1);
    send(&crew.rig, &crew.id, "Go on then", false);
    goes_after(&crew.rig, &crew.id, "Go on then");
    is(&crew.rig, &crew.id, Status::Idle);
    assert_eq!(crew.told(TOGETHER), 2);
}

#[test]
fn what_is_over_or_was_never_handed_over_is_not_told() {
    let crew = crew();
    let helper = crew.hands("Find the slow test");
    crew.asks(&helper);
    crew.rig
        .hub
        .edit(&helper, |r| r.thread.status = Status::Working)
        .unwrap();
    crew.rests();
    assert_eq!(crew.told(MINUTE), 0, "the question was answered in time");
    ends(&crew.rig, &helper);
    is(&crew.rig, &helper, Status::Idle);
    crew.told(TOGETHER);
    let news = crew.hears(1);
    assert!(!news.contains("needs the person"), "{news}");

    let (thread, item) = (helper.clone(), None);
    let Reply::Thread { thread: fork } = crew.rig.call(ThreadCall::Fork { thread, item }) else {
        panic!()
    };
    send(&crew.rig, &fork.id, "Another way", false);
    until("the fork", || (given(&crew.rig, "Another way") == 1).then_some(()));
    let prompt = plain(crew.rig.told(&fork.id).last().unwrap());
    crew.rig.finish(&fork.id, &prompt, "Done");
    crew.rig.hub.edit(&helper, |r| r.shown = None).unwrap();
    crew.rig.hub.edit(&helper, |r| r.thread.unread = false).unwrap();
    assert_eq!(crew.told(MINUTE), 1);
}

#[test]
fn a_later_turn_of_a_helper_does_not_start_a_thread_that_the_person_stopped() {
    let crew = crew();
    let helper = crew.done("Find the slow test");
    crew.stops();
    let more = |text: &str| {
        send(&crew.rig, &helper, text, false);
        goes_after(&crew.rig, &helper, text);
        is(&crew.rig, &helper, Status::Idle);
    };
    more("Look once more");
    assert_eq!(crew.told(MINUTE), 0);
    crew.rig.hub.send_itself(&crew.id, "From a task").unwrap();
    until("the task", || (given(&crew.rig, "From a task") == 1).then_some(()));
    begins(&crew.rig, &crew.id, "From a task");
    let new = crew.done("Draw the icons");
    crew.rests();
    assert_eq!(crew.told(TOGETHER), 1);
    let news = crew.hears(1);
    assert!(news.contains(&new) && !news.contains(&helper), "{news}");
    send(&crew.rig, &crew.id, "Go on then", false);
    goes_after(&crew.rig, &crew.id, "Go on then");
    is(&crew.rig, &crew.id, Status::Idle);
    assert_eq!(crew.told(TOGETHER), 2);
    assert!(crew.hears(2).contains(&helper));
}

#[test]
fn news_that_a_stop_met_on_its_way_waits_for_the_person() {
    let crew = crew();
    let helper = crew.done("Find the slow test");
    crew.rests();
    assert_eq!(crew.told(TOGETHER), 1);
    crew.rig.hub.stop(&crew.id).unwrap();
    until("the stop", || {
        let status = crew.rig.hub.world().thread(&crew.id).unwrap().status;
        (!status.busy()).then_some(())
    });
    assert_eq!((crew.told(MINUTE), queued(&crew.rig, &crew.id).len()), (1, 1));
    send(&crew.rig, &crew.id, "Go on then", false);
    goes_after(&crew.rig, &crew.id, "Go on then");
    assert!(crew.hears(2).contains(&helper));
    is(&crew.rig, &crew.id, Status::Idle);
    assert_eq!(crew.told(MINUTE), 2);
}

#[test]
fn news_that_has_to_wait_for_long_does_not_keep_a_thread_here() {
    let crew = crew();
    crew.done("Find the slow test");
    crew.rests();
    let stays = || crew.rig.hub.world().held_by_helpers(&crew.id).is_err();
    let shows = |status: Status| crew.rig.hub.edit(&crew.id, |r| r.thread.status = status).unwrap();
    assert!(stays());
    drop(shows(Status::Failed));
    assert!(!stays());
    drop(shows(Status::Idle));
    crew.rig.hub.edit(&crew.id, |r| r.ties.woken = 30).unwrap();
    assert!(!stays());
    assert_eq!(crew.rig.hub.world().not_told(&crew.id).len(), 1);
}

#[test]
fn a_wait_of_a_turn_that_is_over_leaves_the_news_to_be_told() {
    let crew = crew();
    let helper = crew.hands("Find the slow test");
    let wait = json!({"thread": helper, "wait": true});
    let (fine, said) = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| crew.agent.call("thread_read", &wait));
        crew.rests();
        waiting.join().unwrap()
    });
    assert_eq!((fine, said.as_str()), (false, "That turn is over"));
    ends(&crew.rig, &helper);
    is(&crew.rig, &helper, Status::Idle);
    assert_eq!(crew.told(TOGETHER), 1);
}

#[test]
fn messages_of_its_own_helpers_do_not_reset_the_count() {
    let crew = crew();
    let helper = crew.hands("Find the slow test");
    crew.rests();
    crew.rig.hub.edit(&crew.id, |r| r.ties.woken = 7).unwrap();
    let count = || {
        let mut world = crew.rig.hub.world();
        world.live(&crew.id).unwrap().record.ties.woken
    };
    let writes = json!({"thread": crew.id, "text": "Half of it is done"});
    let own = Agent::of(&crew.rig, &helper);
    let (fine, said) = own.call("thread_send", &writes);
    assert!(fine, "{said}");
    goes_after(&crew.rig, &crew.id, "Half of it is done");
    is(&crew.rig, &crew.id, Status::Idle);
    assert_eq!(count(), 7);
    send(&crew.rig, &crew.id, "Go on then", false);
    goes_after(&crew.rig, &crew.id, "Go on then");
    assert_eq!(count(), 0);
}

#[test]
fn a_bundle_resets_the_count_when_one_message_in_it_is_of_another_agent() {
    let crew = crew();
    let helpers = [crew.hands("Find the slow test"), crew.hands("Fix the footer")];
    let other = crate::control::done(&crew.rig);
    crew.rests();
    for (senders, left) in [(vec![&helpers[0], &helpers[1]], 7), (vec![&helpers[0], &other], 0)] {
        begins(&crew.rig, &crew.id, "Look again");
        crew.rig.hub.edit(&crew.id, |r| r.ties.woken = 7).unwrap();
        for from in senders {
            let writes = json!({"thread": crew.id, "text": format!("Half of it, {left}")});
            let (fine, said) = Agent::of(&crew.rig, from).call("thread_send", &writes);
            assert!(fine, "{said}");
        }
        ends(&crew.rig, &crew.id);
        goes_after(&crew.rig, &crew.id, &format!("Half of it, {left}"));
        is(&crew.rig, &crew.id, Status::Idle);
        let woken = crew.rig.hub.world().live(&crew.id).unwrap().record.ties.woken;
        assert_eq!(woken, left);
    }
}

#[test]
fn work_that_its_own_agent_stopped_brings_no_older_end_back() {
    let crew = crew();
    let helper = crew.done("Find the slow test");
    let more = json!({"thread": helper, "text": "Now fix it"});
    assert!(crew.agent.call("thread_send", &more).0);
    until("the work", || (given(&crew.rig, "Now fix it") == 1).then_some(()));
    begins(&crew.rig, &helper, "Now fix it");
    assert!(crew.agent.call("thread_stop", &json!({"thread": helper})).0);
    tell(&crew.rig, &helper, cancelled());
    is(&crew.rig, &helper, Status::Idle);
    crew.rests();
    assert_eq!(crew.told(MINUTE), 0);
}

#[test]
fn a_thread_that_moves_takes_along_what_it_was_not_told() {
    let (rig, there) = (rig(), self::rig());
    let (project, _) = both(&rig, &there);
    let far = link(&rig, &there, "full");
    let id = rig.start(&project, true).id;
    begins(&rig, &id, "Fix the login page");
    let agent = Agent::of(&rig, &id);
    let crew = Crew { rig, id, agent };
    crew.done("Find the slow test");
    crew.rests();
    crew.rig
        .hub
        .edit(&crew.id, |r| r.thread.status = Status::Failed)
        .unwrap();
    let place = [("thread", crew.id.as_str()), ("computer", far.as_str())];
    let gone = crew.rig.act("move.to", &place).unwrap().place.unwrap();
    let new = done(&there, gone.rsplit('/').next().unwrap()).id;
    let said = texts(&there.detail(&new));
    let news = said.iter().filter(|t| t.contains("was not told"));
    assert_eq!(news.filter(|t| t.contains("Find the slow test")).count(), 1, "{said:?}");
}

#[test]
fn news_of_helpers_waits_for_less_access_on_a_cloud_machine_and_goes_once_it_is_set() {
    let crew = crew();
    crew.done("Draw the lamp");
    crew.rests();
    let up = Cloud {
        stage: Stage::Runs,
        ..Cloud::default()
    };
    let hub = &crew.rig.hub;
    hub.edit(&crew.id, |r| {
        (r.thread.cloud, r.thread.access) = (Some(up), Access::Full);
    })
    .unwrap();
    away(&crew.rig, Method::Set, ErrorCode::InvalidParams);
    change(&crew.rig, &crew.id, ask());
    for _ in 0..3 {
        hub.tell_of_helpers(now() + MINUTE);
        hub.mind_kept();
    }
    assert_eq!((crew.news().len(), queued(&crew.rig, &crew.id).len()), (0, 1));
    takes_all(&crew.rig.shed);
    let news = until("the news", || {
        hub.mind_kept();
        crew.news().first().cloned()
    });
    assert!(news.contains("Draw the lamp"), "{news}");
    assert_eq!(made(&crew.rig, &crew.id).access, Access::Ask);
}

#[test]
fn a_waiting_helper_hears_who_stopped_it() {
    for by_agent in [true, false] {
        let crew = crew();
        let helper = crew.hands("Check the log");
        let agent = Agent::of(&crew.rig, &helper);
        crate::commands::state(&crew.rig, &helper, &[crate::commands::check()]);
        ends(&crew.rig, &helper);
        crate::commands::state(&crew.rig, &helper, &[]);
        let read = json!({"thread": crew.id, "wait": true});
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| agent.call("thread_read", &read));
            crate::own::waits_on(&crew.rig, &helper, 1);
            let why = if by_agent {
                let (fine, said) = crew.agent.call("thread_stop", &json!({"thread": helper}));
                assert!(fine, "{said}");
                "Another agent stopped this turn"
            } else {
                crew.rig.hub.stop(&helper).unwrap();
                "The person stopped this turn"
            };
            assert_eq!(waiting.join().unwrap(), (false, why.into()));
            assert_eq!(agent.call("thread_read", &read), (false, why.into()));
        });
        assert!(crew.rig.hub.world().threads[&helper].record.parked);
    }
}
