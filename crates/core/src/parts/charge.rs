use super::tests::{shown, store, thread};
use super::*;
use crate::{Reach, Status};

#[test]
fn the_control_thread_is_above_everything_in_every_order_and_nowhere_else() {
    for status in [Status::Working, Status::Idle, Status::Approval, Status::Failed] {
        let control = Thread {
            control: true,
            ..thread("c1", "a", status, "Launch")
        };
        let pinned = Thread {
            pinned: true,
            ..thread("p1", "a", Status::Idle, "")
        };
        let store = store(vec![pinned, control, thread("g1", "a", Status::Idle, "Launch")]);
        for order in ListOrder::ALL {
            let all = store.parts(&Reach::Here, "", None, order);
            assert_eq!((all[0].kind, all[1].kind), (ListKind::Control, ListKind::Pinned));
            let ids: Vec<&str> = all.iter().flat_map(|p| &p.threads).map(|t| t.id.as_str()).collect();
            assert_eq!(ids, ["c1", "p1", "g1"], "{order:?} {status:?}");
            assert_eq!(all[2].count, 1);
        }
    }
}

#[test]
fn the_control_thread_lifts_no_group_and_says_when_its_side_chat_waits() {
    let at = |updated, thread| Thread { updated, ..thread };
    let control = Thread {
        control: true,
        ..at(90, thread("c1", "a", Status::Idle, "Low"))
    };
    let side = Thread {
        parent: Some("c1".into()),
        ..thread("s1", "a", Status::Approval, "")
    };
    let low = at(10, thread("low", "a", Status::Idle, "Low"));
    let high = at(50, thread("high", "a", Status::Idle, "High"));
    let store = store(vec![control, side, low, high]);
    assert_eq!(
        shown(&store, ListOrder::State),
        ["Control thread: c1", "High: high", "Low: low"]
    );
    for order in ListOrder::ALL {
        let first = &store.parts(&Reach::Here, "", None, order)[0];
        assert_eq!(first.threads[0].status, Status::Approval, "{order:?}");
    }
}
