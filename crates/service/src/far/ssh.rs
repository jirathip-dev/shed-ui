use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Weak, mpsc};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shed_ui_core::Event;

use super::{Computer, PLACE, QUICK, client};
use crate::hub::Hub;
use crate::outside::Level;
use crate::{Error, fail};

const ENTER: &str = "exec $SHELL -lc \"exec sh -s\"";
const OPEN: &str = "shed-ui-open";
const SHARED: &str = "%d/.ssh/shed-ui-%C";
const TICK: Duration = Duration::from_secs(1);
const CHECK: u32 = 30;
const LONGEST: u32 = 60;

const HEAD: &str = r#"
PATH="$PATH:$HOME/.local/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin"
export PATH
at="$HOME/.shed-ui"
bin="$at/bin/shed-ui-service"
say() { echo "shed-ui $1 $2"; }
"#;

const LOOK: &str = r#"
say system "$(uname -sm)"
command -v shed >/dev/null 2>&1 && say shed yes
"$bin" --help </dev/null >/dev/null 2>&1 && say program yes
exit 0
"#;

const STOP: &str = r#"
mine() { pgrep -u "$(id -u)" -f "^$bin --port"; }
if mine >/dev/null; then
  kill $(mine)
  n=0
  while mine >/dev/null && [ $n -lt 40 ]; do n=$((n + 1)); sleep 0.25; done
  say stopped yes
fi
"#;

const START: &str = r#"
shed ls </dev/null >/dev/null 2>&1 || shed serve --detach </dev/null >/dev/null 2>&1
ours() { "$bin" thread list --port "$1" </dev/null >/dev/null 2>&1; }
ports="$(cat "$at/far-port" 2>/dev/null) 7795 7796 7797 7798"
port=
for p in $ports; do
  if ours "$p"; then port=$p; break; fi
done
if [ -z "$port" ]; then
  for p in $ports; do
    (trap "" HUP; exec "$bin" --port "$p") >"$at/far.log" 2>&1 </dev/null &
    pid=$!
    n=0
    while [ $n -lt 40 ] && kill -0 $pid 2>/dev/null; do
      if ours "$p"; then port=$p; break 2; fi
      n=$((n + 1))
      sleep 0.25
    done
    kill $pid 2>/dev/null
  done
fi
if [ -z "$port" ]; then
  say trouble "$(tail -n 1 "$at/far.log" 2>/dev/null)"
  exit 0
fi
echo "$port" >"$at/far-port"
say port "$port"
"#;

const CODE: &str = r#"
say code "$("$bin" computer code --port "$port" </dev/null)"
"#;

/// How a computer without an address of its own is reached.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reach {
    pub host: String,
    port: u16,
}

struct Way {
    child: Child,
    local: u16,
}

impl Drop for Way {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

impl Way {
    fn ended(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}

struct Told(Vec<(String, String)>);

impl Told {
    fn read(text: &str) -> Self {
        let lines = text.lines().filter_map(|l| l.strip_prefix("shed-ui ")?.split_once(' '));
        Self(lines.map(|(k, v)| (k.to_owned(), v.trim().to_owned())).collect())
    }

    fn get(&self, key: &str) -> &str {
        let found = self.0.iter().find(|(k, _)| k == key);
        found.map_or("", |(_, value)| value)
    }

    fn port(&self) -> Result<u16, Error> {
        self.get("port").parse().map_err(|_| match self.get("trouble") {
            "" => Error("shed-ui did not start there".into()),
            why => Error(format!("shed-ui did not start there: {why}")),
        })
    }
}

struct Ssh {
    program: PathBuf,
    host: String,
}

fn why(host: &str, said: &str) -> Error {
    if said.contains("Host key verification failed") {
        return Error(format!(
            "This computer does not know {host} yet. Run ssh {host} once in a terminal and check its key"
        ));
    }
    if said.contains("Permission denied") {
        return Error(format!(
            "{host} did not let you in without a password. Set up an SSH key for it first"
        ));
    }
    let last = said.lines().rfind(|l| !l.trim().is_empty());
    Error(last.map_or_else(|| format!("ssh {host} failed"), |l| l.trim().to_owned()))
}

fn system() -> String {
    let os = if cfg!(target_os = "macos") { "Darwin" } else { "Linux" };
    let chip = match std::env::consts::ARCH {
        "aarch64" if cfg!(target_os = "macos") => "arm64",
        chip => chip,
    };
    format!("{os} {chip}")
}

fn free() -> Result<u16, Error> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

impl Ssh {
    fn new(program: &Path, host: &str) -> Result<Self, Error> {
        let host = host.trim();
        if host.is_empty() || host.starts_with('-') || host.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return fail("That is not an SSH address");
        }
        Ok(Self {
            program: program.to_owned(),
            host: host.to_owned(),
        })
    }

    fn command(&self, more: &[&str], run: &str) -> Command {
        let mut ssh = Command::new(&self.program);
        ssh.args(["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10"]);
        ssh.args(["-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3"]);
        ssh.args(more).args(["--", &self.host, run]);
        ssh.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        ssh
    }

    fn give(&self, run: &str, bytes: &[u8]) -> Result<Output, Error> {
        let mut child = self.command(&[], run).spawn()?;
        if let Some(mut input) = child.stdin.take() {
            input.write_all(bytes).ok();
        }
        let out = child.wait_with_output()?;
        if out.status.success() {
            Ok(out)
        } else {
            Err(why(&self.host, &String::from_utf8_lossy(&out.stderr)))
        }
    }

    fn run(&self, parts: &[&str]) -> Result<Told, Error> {
        let script = [&[HEAD], parts].concat().concat();
        let out = self.give(ENTER, script.as_bytes())?;
        Ok(Told::read(&String::from_utf8_lossy(&out.stdout)))
    }

    fn put(&self, program: &Path) -> Result<(), Error> {
        let bytes = std::fs::read(program).map_err(|e| Error(format!("{}: {e}", program.display())))?;
        let run = format!(
            "sh -c 'umask 077; cd && mkdir -p .shed-ui/bin && cd .shed-ui/bin && cat >new && \
             [ $(wc -c <new) -eq {} ] && chmod 700 new && mv -f new shed-ui-service'",
            bytes.len()
        );
        self.give(&run, &bytes).map(drop)
    }

    fn open(&self, local: u16, port: u16) -> Result<Way, Error> {
        let forward = format!("127.0.0.1:{local}:127.0.0.1:{port}");
        let more = ["-o", "ExitOnForwardFailure=yes", "-L", &forward];
        let mut child = self.command(&more, &format!("echo {OPEN}; exec cat")).spawn()?;
        let (told, heard) = mpsc::channel();
        let out = child.stdout.take();
        let err = child.stderr.take();
        let mut way = Way { child, local };
        std::thread::spawn(move || {
            for line in out
                .into_iter()
                .flat_map(|o| BufReader::new(o).lines())
                .map_while(Result::ok)
            {
                if line.trim() == OPEN {
                    told.send(()).ok();
                }
            }
        });
        let (said, words) = mpsc::channel();
        std::thread::spawn(move || {
            for line in err
                .into_iter()
                .flat_map(|e| BufReader::new(e).lines())
                .map_while(Result::ok)
            {
                said.send(line).ok();
            }
        });
        if heard.recv_timeout(Duration::from_secs(30)).is_ok() {
            return Ok(way);
        }
        way.child.kill().ok();
        let said: Vec<String> = words.iter().collect();
        Err(why(&self.host, &said.join("\n")))
    }
}

/// A shell on another computer that runs what it is given.
pub fn shell(program: &Path, host: &str) -> Result<Command, Error> {
    Ok(Ssh::new(program, host)?.command(&["-S", SHARED], ENTER))
}

/// Keep one connection open for a while, for the shells that come next.
pub fn warm(program: &Path, host: &str) -> Result<(), Error> {
    let more = ["-M", "-N", "-f", "-S", SHARED, "-o", "ControlPersist=300"];
    let mut ssh = Ssh::new(program, host)?.command(&more, "");
    ssh.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    ssh.status()?;
    Ok(())
}

impl Hub {
    fn ssh(&self, host: &str) -> Result<Ssh, Error> {
        Ssh::new(&self.config.ssh, host)
    }

    fn install(&self, ssh: &Ssh, seen: &Told, build: Option<&str>) -> Result<(), Error> {
        let there = seen.get("system");
        let own = self.config.relay.as_deref().filter(|_| there == system());
        let Some(program) = build.map(Path::new).or(own) else {
            return fail(format!(
                "{} runs {there}, this computer {}. Build shed-ui-service for it and name that file, or put it there as \
                 ~/.shed-ui/bin/shed-ui-service",
                ssh.host,
                system()
            ));
        };
        ssh.put(program)?;
        if ssh.run(&[LOOK])?.get("program").is_empty() {
            return fail(format!("{} cannot run {}", ssh.host, program.display()));
        }
        Ok(())
    }

    /// Set shed-ui up on a computer you reach over SSH, and link it.
    pub fn link_over_ssh(self: &Arc<Self>, host: &str, level: Level, build: Option<&str>) -> Result<Computer, Error> {
        let ssh = self.ssh(host)?;
        let seen = ssh.run(&[LOOK])?;
        if seen.get("shed").is_empty() {
            return fail(format!("shed is not installed on {}. Install it there first", ssh.host));
        }
        if seen.get("program").is_empty() || build.is_some() {
            self.install(&ssh, &seen, build)?;
        }
        let told = ssh.run(&[START, CODE])?;
        let port = told.port()?;
        let way = ssh.open(free()?, port)?;
        let url = format!("http://127.0.0.1:{}", way.local);
        let (mut new, _) = self.link_computer(&url, told.get("code"), (level, false), None)?;
        new.ssh = Some(Reach { host: ssh.host, port });
        self.save_computer(&new)?;
        self.hold_way(new.clone(), Some(way));
        Ok(new)
    }

    /// Put this version of shed-ui on a computer reached over SSH and start it again.
    pub fn renew_computer(&self, id: &str, build: Option<&str>) -> Result<String, Error> {
        let computer = self.computer(id)?;
        let Some(reach) = &computer.ssh else {
            return fail("This computer is not reached over SSH");
        };
        let ssh = self.ssh(&reach.host)?;
        let seen = ssh.run(&[LOOK])?;
        self.install(&ssh, &seen, build)?;
        let told = ssh.run(&[STOP, START])?;
        told.port()?;
        Ok(if told.get("stopped").is_empty() {
            "The program is there. shed-ui was started another way there, so restart it on that computer".into()
        } else {
            format!("{} runs this version now", computer.name)
        })
    }

    fn save_computer(&self, new: &Computer) -> Result<(), Error> {
        {
            let world = self.world();
            let mut all: Vec<Computer> = world.db.get(PLACE)?.unwrap_or_default();
            if let Some(one) = all.iter_mut().find(|c| c.id == new.id) {
                *one = Computer {
                    off: one.off,
                    ..new.clone()
                };
            }
            world.db.set(PLACE, &all)?;
        }
        self.emit(Event::Resync);
        Ok(())
    }

    /// Keep the way open to every computer reached over SSH.
    pub fn hold_ways(self: &Arc<Self>) {
        let all = self.computers().into_iter().filter(|c| c.ssh.is_some());
        all.for_each(|computer| self.hold_way(computer, None));
    }

    fn hold_way(self: &Arc<Self>, computer: Computer, way: Option<Way>) {
        let hub = Arc::downgrade(self);
        std::thread::spawn(move || Holder { hub, computer }.keep(way));
    }

    fn reopen(&self, computer: &mut Computer) -> Result<Way, Error> {
        let Some(reach) = computer.ssh.clone() else {
            return fail("This computer is not reached over SSH");
        };
        let ssh = self.ssh(&reach.host)?;
        let port = ssh.run(&[START])?.port()?;
        let old = computer.url.rsplit(':').next().and_then(|p| p.parse().ok());
        let same = old.and_then(|local| ssh.open(local, port).ok());
        let way = match same {
            Some(way) => way,
            None => ssh.open(free()?, port)?,
        };
        computer.url = format!("http://127.0.0.1:{}", way.local);
        computer.ssh = Some(Reach { host: ssh.host, port });
        Ok(way)
    }
}

struct Holder {
    hub: Weak<Hub>,
    computer: Computer,
}

impl Holder {
    fn hub(&self) -> Option<Arc<Hub>> {
        let hub = self.hub.upgrade()?;
        let same =
            |c: &Computer| c.id == self.computer.id && c.token == self.computer.token && c.url == self.computer.url;
        hub.computers().iter().any(same).then_some(hub)
    }

    fn rest(&self, ticks: u32) -> Option<()> {
        for _ in 0..ticks {
            std::thread::sleep(TICK);
            self.hub()?;
        }
        Some(())
    }

    fn answers(&self) -> bool {
        let asked = client(QUICK).map(|c| c.get(format!("{}/api/v1/health", self.computer.url)).send());
        matches!(asked, Ok(Ok(_)))
    }

    fn watch(&self, way: &mut Way) -> Option<()> {
        loop {
            for _ in 0..CHECK {
                self.rest(1)?;
                if way.ended() {
                    return Some(());
                }
            }
            if !self.answers() {
                return Some(());
            }
        }
    }

    fn again(&mut self) -> Option<Way> {
        let mut wait = 5;
        loop {
            let hub = self.hub()?;
            let mut new = self.computer.clone();
            if let Ok(way) = hub.reopen(&mut new) {
                self.hub()?;
                hub.save_computer(&new).ok()?;
                self.computer = new;
                return Some(way);
            }
            drop(hub);
            self.rest(wait)?;
            wait = LONGEST.min(wait * 2);
        }
    }

    fn keep(mut self, mut way: Option<Way>) -> Option<()> {
        loop {
            let mut open = match way.take() {
                Some(way) => way,
                None => self.again()?,
            };
            self.watch(&mut open)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_ssh_address_is_taken() {
        let ssh = |host: &str| Ssh::new(Path::new("ssh"), host).map(|s| s.host);
        assert_eq!(ssh(" me@studio ").unwrap(), "me@studio");
        for bad in ["", "-oProxyCommand=x", "studio rm", "a\nb"] {
            assert!(ssh(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn what_a_shell_says_first_is_left_out() {
        let told = Told::read("Welcome!\nshed-ui system Linux x86_64\nshed-ui port 7796\nshed-ui is fine\n");
        assert_eq!((told.get("system"), told.port().unwrap()), ("Linux x86_64", 7796));
        let odd = Told::read("shed-ui trouble no shed\n").port().unwrap_err();
        assert_eq!(odd.0, "shed-ui did not start there: no shed");
    }

    #[test]
    fn a_refused_connection_says_what_to_do() {
        let told = |said| why("studio", said).0;
        assert!(told("Host key verification failed.").contains("Run ssh studio once"));
        assert!(told("me@studio: Permission denied (publickey).").contains("SSH key"));
        assert_eq!(told("\nssh: no route\n\n"), "ssh: no route");
        assert_eq!(told(""), "ssh studio failed");
    }
}
