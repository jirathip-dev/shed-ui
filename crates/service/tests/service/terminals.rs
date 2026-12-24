use crate::rig::{rig, until};
use shed_ui_core::{Reply, TerminalCall};

#[test]
fn a_shell_streams_its_screen_and_only_own_shells_can_be_driven() {
    let rig = rig();
    let project = rig.project(false);
    let id = rig.start(&project, false).id;
    let Reply::Terminal { terminal } = rig.call(TerminalCall::Open { thread: id.clone() }) else {
        panic!()
    };
    rig.call(TerminalCall::Watch {
        terminal: terminal.clone(),
    });
    rig.shed.with(|w| w.write(&terminal, "$ ls"));
    let shown = |t: &str| {
        rig.session
            .store()
            .screens
            .get(t)
            .is_some_and(|s| s.lines.iter().flatten().any(|c| c.text == "$ ls"))
    };
    until("the screen", || shown(&terminal).then_some(()));
    let agent = TerminalCall::Write {
        terminal: format!("ui-{id}"),
        text: "x".into(),
    };
    assert!(rig.session.call(agent).is_err());
    rig.shed.with(|w| w.exit(&terminal, 0)).unwrap();
    until("closed", || rig.detail(&id).terminals.is_empty().then_some(()));
}
