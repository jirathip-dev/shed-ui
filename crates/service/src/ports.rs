use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use shed_ui_core::Port;

use crate::Error;
use shed_ui_forge::git;

struct Listener {
    program: String,
    ports: BTreeSet<u16>,
}

fn listeners(text: &str) -> BTreeMap<u32, Listener> {
    let mut out: BTreeMap<u32, Listener> = BTreeMap::new();
    let mut at = 0;
    for line in text.lines() {
        let Some((mark, rest)) = line.split_at_checked(1) else {
            continue;
        };
        match mark {
            "p" => at = rest.parse().unwrap_or(0),
            "c" => {
                let program = rest.to_owned();
                let ports = BTreeSet::new();
                out.insert(at, Listener { program, ports });
            }
            "n" => {
                let port = rest.rsplit(':').next().and_then(|p| p.parse().ok());
                if let (Some(found), Some(port)) = (out.get_mut(&at), port) {
                    found.ports.insert(port);
                }
            }
            _ => {}
        }
    }
    out
}

fn folders(text: &str) -> BTreeMap<u32, PathBuf> {
    let mut at = 0;
    let mut out = BTreeMap::new();
    for line in text.lines() {
        if let Some(pid) = line.strip_prefix('p') {
            at = pid.parse().unwrap_or(0);
        } else if let Some(folder) = line.strip_prefix('n') {
            out.insert(at, PathBuf::from(folder));
        }
    }
    out
}

/// The servers that programs in `dir` run on this computer, then those of every other folder under `home`.
pub fn list(dir: &Path, home: &Path) -> Result<Vec<Port>, Error> {
    let lsof = |args: &[&str]| git::run(home, "/usr/sbin/lsof", args).map(|(_, out, _)| out);
    let mut found = listeners(&lsof(&["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpcn"])?);
    found.remove(&std::process::id());
    let pids: Vec<String> = found.keys().map(ToString::to_string).collect();
    if pids.is_empty() {
        return Ok(Vec::new());
    }
    let folders = folders(&lsof(&["-a", "-d", "cwd", "-p", &pids.join(","), "-Fpn"])?);
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_owned());
    let (dir, home) = (real(dir), real(home));
    let mut out: BTreeMap<u16, Port> = BTreeMap::new();
    for (pid, listener) in found {
        let Some(folder) = folders.get(&pid).filter(|f| f.starts_with(&home) && **f != home) else {
            continue;
        };
        for port in listener.ports {
            let name = folder.file_name().unwrap_or_default().to_string_lossy();
            let known = Port {
                port,
                program: listener.program.clone(),
                folder: name.into_owned(),
                here: folder.starts_with(&dir),
            };
            out.insert(port, known);
        }
    }
    let mut out: Vec<Port> = out.into_values().collect();
    out.sort_by_key(|p| !p.here);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_address_a_program_listens_on_counts_once() {
        let text = "p12\ncnode\nf20\nn127.0.0.1:5173\nf21\nn[::1]:5173\nf22\nn*:9229\np13\ncvite\nf3\nn*:x\n";
        let found = listeners(text);
        let node = found.get(&12).unwrap();
        assert_eq!(
            (node.program.as_str(), node.ports.iter().copied().collect::<Vec<_>>()),
            ("node", vec![5173, 9229])
        );
        assert!(found.get(&13).unwrap().ports.is_empty());
        assert_eq!(
            folders("p12\nfcwd\nn/a/b\n").get(&12).map(PathBuf::as_path),
            Some(Path::new("/a/b"))
        );
    }
}
