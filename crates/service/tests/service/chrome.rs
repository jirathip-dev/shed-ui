use crate::own::Agent;
use crate::rig::{Rig, rig, rows, told_first, until};
use serde_json::json;
use shed_ui_core::{Command, GlassCall, Reply, Touch};

const BROWSER: &str = r#"
exec perl -MJSON::PP -e '
$| = 1; $/ = "\0"; my $at = "about:blank";
open(my $in, "<&=3"); open(my $out, ">&=4"); $out->autoflush(1);
while (my $line = <$in>) {
  chomp $line; my $ask = decode_json($line); my ($do, $p) = ($ask->{method}, $ask->{params});
  my $say = {};
  $say = {browserContextId => "c1"} if $do eq "Target.createBrowserContext";
  $say = {targetId => "p1"} if $do eq "Target.createTarget";
  $say = {sessionId => "s1"} if $do eq "Target.attachToTarget";
  $say = {data => "aGVsbG8="} if $do eq "Page.captureScreenshot";
  if ($do eq "Page.navigate") {
    exit 1 if $p->{url} =~ /crash/;
    $at = $p->{url};
    $say = {errorText => "net::ERR_CONNECTION_REFUSED"} if $at =~ /:9$/;
    print $out encode_json({method => "Page.javascriptDialogOpening", sessionId => "s1", params => {}}), "\0";
  }
  $at .= "typed-$p->{text}" if $do eq "Input.insertText";
  if ($do eq "Runtime.evaluate") {
    my $code = $p->{expression};
    $say = {result => {value => $code eq "location.href" ? $at : "A page at $at"}};
  }
  next if $do eq "Page.handleJavaScriptDialog";
  print $out encode_json({id => $ask->{id}, result => $say}), "\0";
}'
"#;

fn agent(rig: &Rig) -> Agent {
    let id = rig.start(&rig.project(false), false).id;
    rig.emit(&id, json!({"event": "turn", "prompt": "Look", "agent": []}));
    Agent::of(rig, &id)
}

#[test]
fn an_agent_browses_while_no_app_is_open() {
    let rig = rig();
    rig.program("chrome", BROWSER);
    let agent = agent(&rig);
    let no = agent.call("browser_look", &json!({}));
    assert!(!no.0 && no.1.contains("No page is open"), "{no:?}");
    let seen = agent.call("browser_open", &json!({"url": "3000"}));
    assert!(
        seen.0 && seen.1.contains("A page at http://localhost:3000") && seen.1.contains("can watch it"),
        "{seen:?}"
    );
    let picture = agent.call("browser_picture", &json!({}));
    assert_eq!(std::fs::read(&picture.1).unwrap(), b"hello");
    let page = rig.page("chrome");
    let listed = rows(&page);
    assert_eq!(listed[1].about, "http://localhost:3000");
    let thread = listed[1].thread.clone().unwrap();
    rig.act("chrome.close", &[("thread", &thread)]).unwrap();
    assert_eq!(rows(&told_first(&rig.page("chrome"))).len(), 1);
    assert!(rig.act("chrome.close", &[("thread", &thread)]).is_err());
}

#[test]
fn a_browser_that_fails_is_opened_anew() {
    let rig = rig();
    let agent = agent(&rig);
    let none = agent.call("browser_open", &json!({"url": "3000"}));
    assert!(none.1.contains("get a browser under Settings"), "{none:?}");
    rig.program("chrome", "echo no libraries >&2; exit 1");
    let broken = agent.call("browser_open", &json!({"url": "3000"}));
    assert!(broken.1.contains("did not start: no libraries"), "{broken:?}");
    rig.program("chrome", BROWSER);
    let shut = agent.call("browser_open", &json!({"url": "9"}));
    assert!(shut.1.contains("ERR_CONNECTION_REFUSED"), "{shut:?}");
    let gone = agent.call("browser_open", &json!({"url": "http://localhost:3000/crash"}));
    assert!(!gone.0, "{gone:?}");
    assert!(agent.call("browser_open", &json!({"url": "3000"})).0);
}

#[test]
fn a_person_watches_and_touches_the_page_of_an_agent() {
    let rig = rig();
    rig.program("chrome", BROWSER);
    let agent = agent(&rig);
    let thread = rig.session.store().snapshot.threads[0].id.clone();
    let listed = |rig: &Rig| match rig.call(GlassCall::List { thread: thread.clone() }) {
        Reply::Glasses { glasses } => glasses,
        other => panic!("{other:?}"),
    };
    assert_eq!(listed(&rig), []);
    assert!(agent.call("browser_open", &json!({"url": "3000"})).0);
    let named = || rig.session.store().thread(&thread)?.glass.clone();
    assert_eq!(until("the name", named), "http://localhost:3000");
    let id = listed(&rig)[0].id.clone();
    let seen = rig.runtime.block_on(rig.session.glass(&id, "")).unwrap().unwrap();
    assert_eq!(seen.bytes, b"hello");
    let how = Touch::Write { text: "Kim".into() };
    rig.call(GlassCall::Touch { id: id.clone(), how });
    assert_eq!(listed(&rig)[0].about, "http://localhost:3000typed-Kim");
    let how = Touch::Press { key: "power".into() };
    let odd: Command = GlassCall::Touch { id: id.clone(), how }.into();
    assert!(rig.session.call(odd).is_err());
    rig.call(GlassCall::Close { id: id.clone() });
    until("no name", || named().is_none().then_some(()));
    assert!(rig.runtime.block_on(rig.session.glass(&id, "")).is_err());
    assert!(rig.runtime.block_on(rig.session.glass("other/1", "")).is_err());
}
