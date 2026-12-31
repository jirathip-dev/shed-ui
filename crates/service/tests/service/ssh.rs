use crate::rig::{Rig, rig, rows, until};
use serde_json::json;
use shed_client::proto::Method;
use std::process::Command as Shell;

const FORWARD: &str = r#"
use strict; use IO::Socket::INET; use IO::Select;
my ($from, $to) = @ARGV; $| = 1; $SIG{CHLD} = 'IGNORE';
my $door = IO::Socket::INET->new(LocalAddr => "127.0.0.1:$from", Listen => 9, ReuseAddr => 1) or die "cannot listen\n";
print "shed-ui-open\n";
my $all = IO::Select->new($door, \*STDIN);
while (my @ready = $all->can_read) {
  for my $one (@ready) {
    if ($one != $door) { exit 0 unless sysread(STDIN, my $x, 1); next }
    my $in = $door->accept or next;
    next if fork;
    my $out = IO::Socket::INET->new("127.0.0.1:$to") or exit 1;
    my $both = IO::Select->new($in, $out);
    while (my @said = $both->can_read) {
      for my $s (@said) { sysread($s, my $b, 65536) or exit 0; syswrite($s == $in ? $out : $in, $b) }
    }
  }
}
"#;

const SSH: &str = r#"
here="$(dirname "$0")"
for word; do case "$word" in 127.0.0.1:*) way=$word ;; esac; run=$word; done
echo "$*" >>"$here/ssh.log"
if [ -e "$here/refused" ]; then echo "me@studio: Permission denied (publickey)." >&2; exit 255; fi
if [ -n "$way" ]; then
  echo $$ >"$here/way"
  ports=${way#127.0.0.1:}
  exec perl "$here/forward.pl" "${ports%%:*}" "${way##*:}"
fi
export HOME="$here/far" SHELL=/bin/sh
case "$run" in
  *"exec sh -s"*) { echo "shed() { '$HOME/shed' \"\$@\"; }"; cat; } | sh -c "$run" ;;
  *) exec sh -c "$run" ;;
esac
"#;

const SHED: &str = r#"
case "$1" in
  ls) [ -e "$HOME/shed.log" ] ;;
  *) echo "$*" >>"$HOME/shed.log" ;;
esac
"#;

fn over(here: &Rig, there: &Rig) {
    let at = |name: &str| here.dir.path().join(name);
    std::fs::create_dir_all(at("far/.local/bin")).unwrap();
    std::fs::write(at("forward.pl"), FORWARD).unwrap();
    here.program("ssh", SSH);
    here.program("far/shed", SHED);
    let data = there.dir.path().join("data");
    std::os::unix::fs::symlink(&data, at("far/.shed-ui")).unwrap();
    std::fs::write(data.join("far-port"), there.url.rsplit(':').next().unwrap()).unwrap();
}

fn set_up(here: &Rig, level: &str) -> String {
    let given = [("host", "me@studio"), ("level", level)];
    let place = here.act("computer.ssh", &given).unwrap().place.unwrap();
    place.strip_prefix("computer/").unwrap().to_owned()
}

fn shed_started_once(here: &Rig) {
    let log = std::fs::read_to_string(here.dir.path().join("far/shed.log")).unwrap_or_default();
    assert_eq!(log, "serve --detach\n", "the pretend shed is started, and only once");
}

#[test]
fn a_computer_is_set_up_and_linked_over_ssh() {
    let (here, there) = (rig(), rig());
    over(&here, &there);
    let id = set_up(&here, "full");
    let put = there.dir.path().join("data/bin/shed-ui-service");
    let size = |path: &std::path::Path| std::fs::metadata(path).unwrap().len();
    assert_eq!(size(&put), size(env!("CARGO_BIN_EXE_shed-ui-service").as_ref()));
    let page = here.page(&format!("computer/{id}"));
    assert_eq!(page.about, "Full access");
    assert!(
        rows(&page)
            .iter()
            .any(|r| r.title == "Address" && r.about == "Over SSH, me@studio")
    );
    let start = [("computer", id.as_str()), ("text", "Look around"), ("project", "")];
    here.act("far.start", &start).unwrap();
    until("the thread there", || {
        there.session.store().snapshot.threads.first().cloned()
    });
    let told = here.act("computer.renew", &[("id", &id)]).unwrap().text.unwrap();
    assert!(told.contains("restart it on that computer"), "{told}");
    here.act("computer.forget", &[("id", &id)]).unwrap();
    assert!(there.hub.outsiders().is_empty() && here.hub.computers().is_empty());
    shed_started_once(&here);
}

#[test]
fn a_lost_way_opens_again() {
    let (here, there) = (rig(), rig());
    over(&here, &there);
    let id = set_up(&here, "ask");
    here.act("computer.hand", &[("id", &id), ("on", "false")]).unwrap();
    let way = || std::fs::read_to_string(here.dir.path().join("way")).unwrap();
    let first = way();
    let killed = Shell::new("kill").arg(first.trim()).status().unwrap();
    assert!(killed.success());
    let again = until("a new way", || {
        Some(way()).filter(|now| !now.is_empty() && *now != first)
    });
    assert_ne!(again, first);
    until("an answer", || {
        let page = here.page(&format!("computer/{id}"));
        page.actions.iter().any(|a| a.name == "New thread…").then_some(())
    });
    assert!(here.hub.computers()[0].off, "what was turned off stays off");
    shed_started_once(&here);
}

#[test]
fn what_stands_in_the_way_is_said() {
    let (here, there) = (rig(), rig());
    over(&here, &there);
    let no = |host: &str| {
        let given = [("host", host), ("level", "ask")];
        here.act("computer.ssh", &given).unwrap_err().to_string()
    };
    assert!(no("-oProxyCommand=x").contains("not an SSH address"));
    std::fs::write(here.dir.path().join("refused"), "").unwrap();
    assert!(no("studio").contains("Set up an SSH key"));
    std::fs::remove_file(here.dir.path().join("refused")).unwrap();
    here.program("far/.local/bin/uname", "echo Linux riscv64");
    here.program("far/.profile", "PATH=\"$HOME/.local/bin:$PATH\"");
    let odd = no("studio");
    assert!(odd.contains("studio runs Linux riscv64, this computer"), "{odd}");
    here.shed.answer(Method::MachineLs, json!([]));
    let page = here.page("machines");
    assert!(rows(&page).iter().any(|r| r.title == "A computer you reach over SSH"));
    assert_eq!(here.hub.computers().len(), 0);
}
