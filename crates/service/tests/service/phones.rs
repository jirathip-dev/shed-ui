use crate::own::Agent;
use crate::rig::{Rig, rig, rows, until};
use serde_json::json;
use shed_ui_core::{Glass, GlassCall, Page, Reply, ThreadCall, Touch};
use std::process::Command;

const XCRUN: &str = r#"
here="$(dirname "$0")"
echo "$*" >>"$here/used.log"
state=$(cat "$here/state" 2>/dev/null || echo Shutdown)
case "$2 $3" in
"list devices") echo '{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-27-2": [{"udid": "A1", "name": "Pocket", "state": "'$state'"}]}}' ;;
"bootstatus A1") echo Booted >"$here/state" ;;
"shutdown A1") echo Shutdown >"$here/state" ;;
"io A1") printf 'a picture' ;;
"push A1") cat >>"$here/used.log" ;;
"location A1") [ "$4" = clear ] || [ "$5" = 13.7,100.5 ] || { echo "Odd place" >&2; exit 2; } ;;
"listapps A1") echo no ;;
esac
"#;

const NODE: &str = r#"
case "$1" in
-e) exit 0 ;;
-v) echo v22.23.2; exit 0 ;;
esac
name=$(basename "$1"); shift
echo "$name $*" >>"$(dirname "$0")/used.log"
case "$name $1 $2" in
"serve-sim.js ui status") echo '{"appearance":"light","voiceover":"off"}' ;;
"serve-sim.js type "*) echo "No keyboard" >&2; exit 1 ;;
"agent-device.mjs press "*) echo "pressed in $(pwd)"; exit 3 ;;
esac
"#;

const ADB: &str = r#"
here="$(dirname "$0")"
echo "$*" >>"$here/used.log"
[ -e "$here/running" ] && one='emulator-5554 device model:sdk'
case "$*" in
"devices"*) printf 'List of devices attached\n%s\nR5 device model:Pixel_9\n' "$one" ;;
*"emu avd name") echo Tablet; echo OK ;;
*"emu kill") rm "$here/running" ;;
*boot_completed) echo 1 ;;
*release) echo 16 ;;
*product.model) echo 'Pixel 9' ;;
*screencap*) printf '\211PNG\r\n\032\n\000\000\000\015IHDR\000\000\001\000\000\000\002\000rest' ;;
esac
"#;

const EMULATOR: &str = r#"
[ "$1" = -list-avds ] && echo Tablet && exit 0
touch "$(dirname "$0")/running"
while [ -e "$(dirname "$0")/running" ]; do sleep 0.1; done
"#;

fn ready() -> (Rig, String) {
    let rig = rig();
    rig.program("xcrun", XCRUN);
    rig.program("node", NODE);
    rig.program("npm", "exit 0");
    let thread = rig.start(&rig.project(false), false).id;
    rig.act("phone.use", &[("on", "true")]).unwrap();
    rig.act("phone.get", &[("host", "")]).unwrap();
    (rig, thread)
}

fn used(rig: &Rig) -> String {
    std::fs::read_to_string(rig.dir.path().join("used.log")).unwrap_or_default()
}

fn glasses(rig: &Rig, thread: &str) -> Vec<Glass> {
    match rig.call(GlassCall::List { thread: thread.into() }) {
        Reply::Glasses { glasses } => glasses,
        other => panic!("{other:?}"),
    }
}

fn touch(rig: &Rig, id: &str, how: Touch) {
    rig.call(GlassCall::Touch { id: id.into(), how });
}

fn names(page: &Page) -> Vec<String> {
    rows(page).iter().map(|r| r.title.clone()).collect()
}

#[test]
fn a_person_opens_a_simulator_beside_a_thread_and_uses_it() {
    let (rig, thread) = ready();
    let page = rig.page(&format!("phones/{thread}"));
    assert_eq!(names(&page)[1], "Pocket");
    let open = rows(&page)[1].actions[0].clone();
    assert_eq!(open.name, "Start and open");
    let args: Vec<(&str, &str)> = open.args.iter().map(|a| (&*a.key, &*a.value)).collect();
    let done = rig.act(&open.act, &args).unwrap();
    assert_eq!(done.thread, Some(thread.clone()));
    let named = || rig.session.store().thread(&thread)?.glass.clone();
    assert_eq!(until("the name", named), "Pocket, iOS 27.2");
    let glass = glasses(&rig, &thread).remove(0);
    let seen = rig.runtime.block_on(rig.session.glass(&glass.id, "")).unwrap().unwrap();
    assert_eq!(seen.bytes, b"a picture");
    touch(&rig, &glass.id, Touch::Tap { x: 2_500, y: 5_000 });
    touch(&rig, &glass.id, Touch::Write { text: "Kim's".into() });
    let all = used(&rig);
    assert!(all.contains("serve-sim.js tap 0.25 0.5 -d A1"), "{all}");
    assert!(
        all.contains("agent-device.mjs type Kim's --session shed-ui-hand"),
        "{all}"
    );
    rig.act(&open.act, &args).unwrap();
    assert_eq!(glasses(&rig, &thread).len(), 1);
    rig.program("adb", ADB);
    rig.act("phone.show", &[("host", ""), ("id", "R5"), ("thread", &thread)])
        .unwrap();
    let both = glasses(&rig, &thread);
    let listed: Vec<&str> = both.iter().map(|g| &*g.name).collect();
    assert_eq!(listed, ["Pixel 9", "Pocket"]);
    for one in both {
        rig.call(GlassCall::Close { id: one.id });
    }
    until("no name", || named().is_none().then_some(()));
    assert_eq!(rows(&rig.page("phones"))[2].actions[0].name, "Turn off");
}

const ENDED: &str = r#"
n=0
while kill -0 "$(cat "$0/film")" 2>/dev/null; do
  n=$((n + 1))
  [ $n -lt 80 ] || exit 1
  sleep 0.1
done
"#;

fn ended(rig: &Rig) -> bool {
    let wait = Command::new("sh").args(["-c", ENDED]).arg(rig.dir.path()).status();
    wait.unwrap().success()
}

fn seen(rig: &Rig, glass: &Glass, wanted: impl Fn(&[u8]) -> bool) {
    let mut mark = String::new();
    for _ in 0..20 {
        let look = rig.session.glass(&glass.id, &mark);
        if let Some(sight) = rig.runtime.block_on(look).unwrap() {
            if wanted(&sight.bytes) {
                return;
            }
            mark = sight.mark;
        }
    }
    panic!("the picture did not come");
}

const FRAME: &[u8] = b"\xff\xd8\xffone\xff\xd9";

#[test]
fn a_simulator_is_seen_as_a_video_until_it_is_turned_or_closed() {
    let (rig, thread) = ready();
    let address = r#"[ "$2" = --detach ] && echo '{"streamUrl":"http://127.0.0.1:1/A1/stream.mjpeg"}'"#;
    rig.program("node", &format!("{address}\n{NODE}"));
    rig.program(
        "curl",
        r#"
here="$(dirname "$0")"
case "$*" in
*/A1/config) cat "$here/way"; exit ;;
esac
echo $$ >"$here/film"
printf -- '--frame\r\n\r\n\377\330\377one\377\331\r\n--frame\r\n'
exec tail -f /dev/null
"#,
    );
    let way = rig.dir.path().join("way");
    std::fs::write(&way, r#"{"width":1,"orientation":"portrait"}"#).unwrap();
    rig.act("phone.show", &[("host", ""), ("id", "A1"), ("thread", &thread)])
        .unwrap();
    let glass = glasses(&rig, &thread).remove(0);
    seen(&rig, &glass, |b| b == FRAME);
    std::fs::write(&way, r#"{"width":1,"orientation":"landscape_left"}"#).unwrap();
    touch(
        &rig,
        &glass.id,
        Touch::Press {
            key: "turn left".into(),
        },
    );
    seen(&rig, &glass, |b| b == b"a picture");
    assert!(ended(&rig));
    std::fs::write(&way, r#"{"width":1,"orientation":"portrait"}"#).unwrap();
    touch(&rig, &glass.id, Touch::Press { key: "upright".into() });
    seen(&rig, &glass, |b| b == FRAME);
    rig.call(GlassCall::Close { id: glass.id });
    assert!(ended(&rig));
}

#[test]
fn an_android_phone_is_seen_as_a_video_where_there_is_ffmpeg() {
    let (rig, thread) = ready();
    rig.program("adb", ADB);
    rig.program(
        "ffmpeg",
        "echo $$ >\"$(dirname \"$0\")/film\"\nprintf '\\377\\330\\377one\\377\\331'\nexec tail -f /dev/null",
    );
    rig.act("phone.show", &[("host", ""), ("id", "R5"), ("thread", &thread)])
        .unwrap();
    let glass = glasses(&rig, &thread).remove(0);
    seen(&rig, &glass, |b| b == FRAME);
    seen(&rig, &glass, |b| b.starts_with(b"\x89PNG"));
    touch(&rig, &glass.id, Touch::Tap { x: 5_000, y: 5_000 });
    assert!(used(&rig).contains("input tap 128 256"));
    rig.call(GlassCall::Close { id: glass.id });
    assert!(ended(&rig));
}

#[test]
fn the_settings_of_a_simulator_are_changed_from_its_page() {
    let (rig, thread) = ready();
    rig.act("phone.show", &[("host", ""), ("id", "A1"), ("thread", &thread)])
        .unwrap();
    let place = glasses(&rig, &thread)[0].place.clone().unwrap();
    let slot = place.strip_prefix("phone/").unwrap();
    let page = rig.page(&place);
    assert_eq!(rows(&page)[0].side, "Light");
    let act = |verb: &str, more: &[(&str, &str)]| {
        let args = [&[("slot", slot)], more].concat();
        rig.act(&format!("phone.{verb}"), &args)
    };
    act("set", &[("key", "voiceover"), ("value", "on")]).unwrap();
    act("place", &[("at", "13.7, 100.5")]).unwrap();
    act("place", &[]).unwrap();
    act("push", &[("app", "com.shop"), ("text", "It's \"here\"")]).unwrap();
    act("right", &[("app", "com.shop"), ("right", "camera"), ("give", "false")]).unwrap();
    assert!(act("visit", &[("url", "--help")]).is_err());
    assert!(act("place", &[("at", "95, 0")]).is_err());
    let all = used(&rig);
    for one in [
        "ui voiceover on -d A1",
        "{\"aps\":{\"alert\":\"It's \\\"here\\\"\"}}",
        "privacy A1 revoke camera com.shop",
    ] {
        assert!(all.contains(one), "{one} in {all}");
    }
    let done = act("close", &[("off", "true")]).unwrap();
    assert_eq!(done.place, Some(format!("phones/{thread}")));
    assert!(used(&rig).contains("shutdown A1") && rig.page(&format!("phones/{thread}")).blocks.len() > 3);
    assert_eq!(glasses(&rig, &thread), []);
}

#[test]
fn an_agent_starts_an_emulator_and_drives_it() {
    let (rig, thread) = ready();
    rig.program("adb", ADB);
    rig.program("emulator", EMULATOR);
    rig.emit(&thread, json!({"event": "turn", "prompt": "Test it", "agent": []}));
    let agent = Agent::of(&rig, &thread);
    let list = agent.call("device_list", &json!({}));
    assert!(list.1.contains("- Tablet (Android, off), id Tablet"), "{list:?}");
    assert!(!agent.call("device_picture", &json!({})).0);
    let open = agent.call("device_open", &json!({"device": "tablet"}));
    assert!(open.0 && open.1.contains("Tablet is open as device"), "{open:?}");
    let did = agent.call("device_do", &json!({"arguments": ["press", "@e3"]}));
    let cwd = rig.session.store().thread(&thread).unwrap().cwd.clone();
    let cwd = std::fs::canonicalize(cwd).unwrap();
    assert!(
        did.0 && did.1.contains(&format!("pressed in {}", cwd.display())),
        "{did:?}"
    );
    assert!(used(&rig).contains("press @e3 --platform android --serial emulator-5554 --session shed-ui-"));
    for no in [["daemon", "stop"], ["press", "--serial=R5"]] {
        assert!(!agent.call("device_do", &json!({"arguments": no})).0, "{no:?}");
    }
    let picture = agent.call("device_picture", &json!({}));
    assert!(picture.1.contains("Device.png"), "{picture:?}");
    let glass = glasses(&rig, &thread).remove(0);
    touch(&rig, &glass.id, Touch::Tap { x: 5_000, y: 5_000 });
    assert!(used(&rig).contains("input tap 128 256"));
    assert!(agent.call("device_close", &json!({"off": true})).0);
    until("the end", || (!rig.dir.path().join("running").exists()).then_some(()));
}

#[test]
fn an_agent_asks_before_it_uses_a_real_phone() {
    let (rig, thread) = ready();
    rig.program("adb", ADB);
    rig.emit(&thread, json!({"event": "turn", "prompt": "Test it", "agent": []}));
    let agent = Agent::of(&rig, &thread);
    let open = std::thread::scope(|scope| {
        let asking = scope.spawn(|| agent.call("device_open", &json!({"device": "Pixel 9"})));
        let asked = until("the question", || rig.detail(&thread).approval);
        assert!(format!("{asked:?}").contains("Use a phone"), "{asked:?}");
        rig.call(ThreadCall::Answer {
            thread: thread.clone(),
            approval: asked.id,
            asking: None,
            choice: "fill".into(),
        });
        asking.join().unwrap()
    });
    assert!(open.0, "{open:?}");
    let place = glasses(&rig, &thread)[0].place.clone().unwrap();
    let page = rig.page(&place);
    assert_eq!(page.actions.len(), 1);
    assert!(!names(&page).contains(&"Location".to_owned()));
}

#[test]
fn devices_of_another_computer_are_reached_over_ssh() {
    let (rig, thread) = ready();
    let far = "PATH=\"$(dirname \"$0\")/far:$PATH\" HOME=\"$(dirname \"$0\")/far\" exec /bin/sh -s";
    rig.program("ssh", &format!("echo \"$*\" >>\"$(dirname \"$0\")/ssh.log\"\n{far}"));
    std::fs::create_dir(rig.dir.path().join("far")).unwrap();
    rig.program("far/xcrun", XCRUN);
    rig.program("far/node", NODE);
    rig.act("phone.host", &[("host", "me@studio")]).unwrap();
    assert!(rig.act("phone.host", &[("host", "me@studio")]).is_err());
    assert!(rig.act("phone.host", &[("host", "-oProxyCommand=x")]).is_err());
    let args = [("host", "me@studio"), ("id", "Pocket"), ("thread", &*thread)];
    rig.act("phone.show", &args).unwrap();
    let glass = glasses(&rig, &thread).remove(0);
    let seen = rig.runtime.block_on(rig.session.glass(&glass.id, "")).unwrap().unwrap();
    assert_eq!(seen.bytes, b"a picture");
    let log = std::fs::read_to_string(rig.dir.path().join("far/used.log")).unwrap();
    assert!(log.contains("bootstatus A1 -b") && !used(&rig).contains("bootstatus"));
    rig.act("phone.forget", &[("host", "me@studio")]).unwrap();
    assert_eq!(glasses(&rig, &thread), []);
    assert!(rig.act("phone.show", &args).is_err());
}

#[test]
fn nothing_runs_until_devices_are_turned_on() {
    let (rig, thread) = ready();
    rig.act("phone.show", &[("host", ""), ("id", "A1"), ("thread", &thread)])
        .unwrap();
    rig.act("phone.use", &[("on", "false")]).unwrap();
    assert_eq!(glasses(&rig, &thread), []);
    std::fs::remove_file(rig.dir.path().join("used.log")).unwrap();
    assert_eq!(names(&rig.page("phones")), ["Use simulators and phones"]);
    assert!(
        rig.act("phone.show", &[("host", ""), ("id", "A1"), ("thread", &thread)])
            .is_err()
    );
    assert!(!used(&rig).contains("list devices"));
}
