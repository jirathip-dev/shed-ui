use std::io::{Read as _, Write as _};
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use crate::{Error, fail};

const PLACES: &str = r#"
for at in "$ANDROID_HOME" "$ANDROID_SDK_ROOT" "$HOME/Library/Android/sdk" "$HOME/Android/Sdk"; do
  [ -n "$at" ] && [ -d "$at/platform-tools" ] && ANDROID_HOME="$at" && break
done
[ -n "$ANDROID_HOME" ] && export ANDROID_HOME && PATH="$PATH:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator"
PATH="$PATH:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin"
"#;

const NODE: &str = r#"
fits() { "$1" -e 'const [a, b] = process.versions.node.split(".").map(Number); process.exit(a > 22 || (a === 22 && b >= 12) ? 0 : 1)' 2>/dev/null; }
for at in "$(command -v node)" "$HOME"/.nvm/versions/node/*/bin/node "$HOME"/.config/nvm/versions/node/*/bin/node "$HOME/.volta/bin/node"; do
  [ -x "$at" ] && fits "$at" && node="$at" && PATH="$(dirname "$at"):$PATH" && break
done
export PATH AGENT_DEVICE_STATE_DIR="$T/agent"
serve_sim() { "$node" "$T/tools/node_modules/serve-sim/dist/serve-sim.js" "$@"; }
agent_device() { "$node" "$T/tools/node_modules/agent-device/bin/agent-device.mjs" "$@"; }
"#;

/// A computer that has simulators and phones: this one, or one over SSH.
#[derive(Debug, Clone)]
pub struct Bench {
    pub host: String,
    pub ssh: PathBuf,
    /// Where the helpers are on this computer.
    pub folder: PathBuf,
    /// The only place programs are taken from, instead of the usual ones.
    pub only: Option<PathBuf>,
}

/// A text as one word of a shell.
pub fn word(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn last(said: &[u8]) -> String {
    let text = String::from_utf8_lossy(said);
    let line = text.lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default();
    line.trim().chars().take(400).collect()
}

fn kill(group: u32) {
    let all = format!("-{group}");
    let mut kill = Command::new("kill");
    kill.args(["-9", "--", &all]).stderr(Stdio::null()).status().ok();
}

impl Bench {
    fn head(&self) -> String {
        if !self.host.is_empty() {
            return format!("T=\"$HOME/.shed-ui/devices\"{PLACES}{NODE}");
        }
        let folder = word(&self.folder.to_string_lossy());
        self.only.as_ref().map_or_else(
            || format!("T={folder}{PLACES}{NODE}"),
            |only| {
                let only = word(&only.to_string_lossy());
                format!("T={folder}\nPATH={only}:/usr/bin:/bin{NODE}")
            },
        )
    }

    /// Start a script there, with the programs for devices at hand, in a group of its own.
    pub fn begin(&self, script: &str, trouble: bool) -> Result<Child, Error> {
        let whole = format!("main() {{\n{}\n{script}\n}}\nmain </dev/null\n", self.head());
        let mut command = if self.host.is_empty() {
            let mut shell = Command::new("/bin/sh");
            shell.arg("-s");
            shell
        } else {
            crate::far::shell(&self.ssh, &self.host)?
        };
        command.process_group(0);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(if trouble {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        let mut child = command.spawn()?;
        if let Some(mut input) = child.stdin.take() {
            input.write_all(whole.as_bytes()).ok();
        }
        Ok(child)
    }

    /// End a script and all it started.
    pub fn end(child: &mut Child) {
        kill(child.id());
        child.wait().ok();
    }

    /// Run a script there. What it prints.
    pub fn run(&self, script: &str, limit: Duration) -> Result<Vec<u8>, Error> {
        let mut child = self.begin(script, true)?;
        let group = child.id();
        let (told, heard) = channel();
        std::thread::spawn(move || {
            let mut said = child.stderr.take();
            let trouble = std::thread::spawn(move || {
                let mut all = Vec::new();
                if let Some(said) = said.as_mut() {
                    said.read_to_end(&mut all).ok();
                }
                all
            });
            let mut out = Vec::new();
            if let Some(from) = child.stdout.as_mut() {
                from.read_to_end(&mut out).ok();
            }
            let ended = child.wait();
            told.send((ended, out, trouble.join().unwrap_or_default())).ok();
        });
        match heard.recv_timeout(limit) {
            Ok((Ok(ended), out, _)) if ended.success() => Ok(out),
            Ok((_, out, trouble)) => {
                let why = [last(&trouble), last(&out)].into_iter().find(|w| !w.is_empty());
                fail(why.unwrap_or_else(|| "The device did not answer".into()))
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                kill(group);
                fail("The device took too long")
            }
        }
    }

    pub fn text(&self, script: &str, limit: Duration) -> Result<String, Error> {
        let out = self.run(script, limit)?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bench(dir: &tempfile::TempDir) -> Bench {
        Bench {
            host: String::new(),
            ssh: "ssh".into(),
            folder: dir.path().join("it's here"),
            only: Some(dir.path().to_owned()),
        }
    }

    #[test]
    fn a_script_gives_what_it_prints_or_why_not() {
        let dir = tempfile::tempdir().unwrap();
        let bench = bench(&dir);
        let long = Duration::from_secs(20);
        let echo = |text: &str| bench.text(&format!("printf %s {}", word(text)), long).unwrap();
        assert_eq!(echo("it's $HOME `here`"), "it's $HOME `here`");
        assert!(bench.text("echo \"$T\"", long).unwrap().ends_with("it's here\n"));
        assert_eq!(
            bench.run("echo first >&2; echo why >&2; exit 3", long).unwrap_err().0,
            "why"
        );
        assert_eq!(bench.run("cat", long).unwrap(), b"");
        let slow = bench.run("sleep 60", Duration::from_millis(200)).unwrap_err();
        assert!(slow.0.contains("too long"));
    }
}
