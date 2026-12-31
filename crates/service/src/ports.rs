use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use shed_ui_core::Port;

use crate::{Error, fail};
use shed_ui_forge::git;

const LSOF: &str = "/usr/sbin/lsof";
const PROC: &str = "/proc";
const LISTENS: &str = "0A";
const DEEPEST: usize = 64;

struct Listener {
    program: String,
    ports: BTreeSet<u16>,
}

type Servers = BTreeMap<u32, (Listener, PathBuf)>;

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

fn listed(home: &Path) -> Result<BTreeMap<u32, Listener>, Error> {
    let args = ["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpcn"];
    Ok(listeners(&git::run(home, LSOF, &args)?.1))
}

fn from_lsof(home: &Path) -> Result<Servers, Error> {
    let mut found = listed(home)?;
    found.remove(&std::process::id());
    let pids: Vec<String> = found.keys().map(ToString::to_string).collect();
    if pids.is_empty() {
        return Ok(Servers::new());
    }
    let args = ["-a", "-d", "cwd", "-p", &pids.join(","), "-Fpn"];
    let mut folders = folders(&git::run(home, LSOF, &args)?.1);
    let whole = |(pid, listener)| Some((pid, (listener, folders.remove(&pid)?)));
    Ok(found.into_iter().filter_map(whole).collect())
}

fn sockets(table: &str) -> BTreeMap<u64, u16> {
    let row = |line: &str| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (state, inode) = (words.get(3)?, words.get(9)?.parse().ok()?);
        let (_, port) = words.get(1)?.rsplit_once(':')?;
        (*state == LISTENS).then_some((inode, u16::from_str_radix(port, 16).ok()?))
    };
    table.lines().filter_map(row).collect()
}

fn program(process: &Path) -> String {
    let file = process.join("exe").read_link().unwrap_or_default();
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    if name.is_empty() {
        let short = std::fs::read_to_string(process.join("comm")).unwrap_or_default();
        return short.trim().to_owned();
    }
    name.trim_end_matches(" (deleted)").to_owned()
}

fn status(process: &Path, name: &str) -> Option<Vec<u32>> {
    let text = std::fs::read_to_string(process.join("status")).ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))?;
    line.split_whitespace().map(|n| n.parse().ok()).collect()
}

fn users(process: &Path) -> Option<(u32, u32)> {
    let all = status(process, "Uid")?;
    Some((*all.first()?, *all.get(1)?))
}

fn open(proc: &Path) -> Result<BTreeMap<u64, u16>, Error> {
    let table = |name: &str| std::fs::read_to_string(proc.join("net").join(name));
    let mut open = sockets(&table("tcp")?);
    open.extend(sockets(&table("tcp6").unwrap_or_default()));
    Ok(open)
}

fn server(process: &Path, open: &BTreeMap<u64, u16>, user: u32) -> Option<(Listener, PathBuf)> {
    if users(process)? != (user, user) {
        return None;
    }
    let port = |held: std::fs::DirEntry| {
        let held = held.path().read_link().ok()?;
        let inode = held.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?;
        open.get(&inode.parse().ok()?).copied()
    };
    let held = std::fs::read_dir(process.join("fd")).ok()?.flatten();
    let ports: BTreeSet<u16> = held.filter_map(port).collect();
    let program = program(process);
    let folder = process.join("cwd").read_link().ok()?;
    (!ports.is_empty()).then_some((Listener { program, ports }, folder))
}

fn own_user(proc: &Path) -> Result<u32, Error> {
    let own = std::process::id().to_string();
    let me = proc.join("self");
    let here = me.read_link().is_ok_and(|to| to == Path::new(&own));
    match users(&me).filter(|_| here) {
        Some((_, user)) => Ok(user),
        None => fail("This computer does not tell which programs run here, so their ports are not known"),
    }
}

fn all_in(proc: &Path) -> Result<Servers, Error> {
    let (user, open) = (own_user(proc)?, open(proc)?);
    let server = |process: std::fs::DirEntry| {
        let pid = process.file_name().to_str()?.parse().ok()?;
        Some((pid, server(&process.path(), &open, user)?))
    };
    Ok(std::fs::read_dir(proc)?.flatten().filter_map(server).collect())
}

fn from_proc(proc: &Path) -> Result<Servers, Error> {
    let mut found = all_in(proc)?;
    found.remove(&std::process::id());
    Ok(found)
}

#[derive(Clone, PartialEq)]
struct Owner {
    pid: u32,
    server: Port,
    folder: PathBuf,
}

fn running(dir: &Path, home: &Path) -> Result<BTreeMap<u16, Vec<Owner>>, Error> {
    let found = if cfg!(target_os = "macos") {
        from_lsof(home)?
    } else {
        from_proc(Path::new(PROC))?
    };
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_owned());
    let (dir, home) = (real(dir), real(home));
    let mut out: BTreeMap<u16, Vec<Owner>> = BTreeMap::new();
    let inside = |f: &Path| f.starts_with(&home) && f != home;
    for (pid, (listener, folder)) in found.into_iter().filter(|(_, (_, f))| inside(f)) {
        for port in listener.ports {
            let name = folder.file_name().unwrap_or_default().to_string_lossy();
            let server = Port {
                port,
                program: listener.program.clone(),
                folder: name.into_owned(),
                here: folder.starts_with(&dir),
            };
            let folder = folder.clone();
            out.entry(port).or_default().push(Owner { pid, server, folder });
        }
    }
    Ok(out)
}

fn asked_parent(pid: u32) -> Option<u32> {
    let args = ["-o", "ppid=", "-p", &pid.to_string()];
    git::run(Path::new("/"), "ps", &args).ok()?.1.trim().parse().ok()
}

fn parent(pid: u32) -> Option<u32> {
    if cfg!(target_os = "macos") {
        return asked_parent(pid);
    }
    let process = Path::new(PROC).join(pid.to_string());
    status(&process, "PPid")?.first().copied()
}

fn lineage(pid: u32, parent: &impl Fn(u32) -> Option<u32>) -> (Vec<u32>, bool) {
    let mut line = vec![pid];
    while let Some(last) = line.last().copied().filter(|last| *last > 1) {
        match parent(last).filter(|_| line.len() < DEEPEST) {
            Some(next) => line.push(next),
            None => return (line, false),
        }
    }
    (line, true)
}

fn head(owners: &[Owner], parent: impl Fn(u32) -> Option<u32>) -> Option<&Owner> {
    if let [only] = owners {
        return Some(only);
    }
    let lines = owners.iter().map(|o| lineage(o.pid, &parent));
    let lines: Vec<Vec<u32>> = lines
        .map(|(line, whole)| whole.then_some(line))
        .collect::<Option<_>>()?;
    let above_all = |o: &&Owner| lines.iter().all(|line| line.contains(&o.pid));
    owners.iter().find(above_all)
}

fn holds_us(pid: u32, own: u32, parent: impl Fn(u32) -> Option<u32>) -> bool {
    let (line, whole) = lineage(own, &parent);
    !whole || line.contains(&pid)
}

fn unchanged(proc: &Path, owner: &Owner) -> Result<bool, Error> {
    let process = proc.join(owner.pid.to_string());
    let now = server(&process, &open(proc)?, own_user(proc)?);
    Ok(now.is_some_and(|(listener, folder)| {
        listener.ports.contains(&owner.server.port)
            && listener.program == owner.server.program
            && folder == owner.folder
    }))
}

fn listens(home: &Path, port: u16) -> Result<bool, Error> {
    if cfg!(target_os = "macos") {
        return Ok(listed(home)?.values().any(|l| l.ports.contains(&port)));
    }
    Ok(open(Path::new(PROC))?.values().any(|p| *p == port))
}

/// The programs on this computer that listen on a port.
pub fn listening() -> Result<BTreeSet<i32>, Error> {
    let all: Vec<u32> = if cfg!(target_os = "macos") {
        listed(Path::new("/"))?.into_keys().collect()
    } else {
        all_in(Path::new(PROC))?.into_keys().collect()
    };
    Ok(all.into_iter().filter_map(|pid| i32::try_from(pid).ok()).collect())
}

/// The servers that programs in `dir` run on this computer, then those of every other folder under `home`.
pub fn list(dir: &Path, home: &Path) -> Result<Vec<Port>, Error> {
    let all = running(dir, home)?;
    let first = |owners: &Vec<Owner>| {
        let near = || owners.iter().find(|o| o.server.here).or(owners.first());
        head(owners, parent).or_else(near).map(|o| o.server.clone())
    };
    let mut out: Vec<Port> = all.values().filter_map(first).collect();
    out.sort_by_key(|p| !p.here);
    Ok(out)
}

/// Ask the program behind one of the listed ports to end, and wait until nothing listens there.
pub fn stop(dir: &Path, home: &Path, port: u16) -> Result<(), Error> {
    let owners = running(dir, home)?.remove(&port).unwrap_or_default();
    if owners.is_empty() {
        return fail("That server is gone already");
    }
    let Some(owner) = head(&owners, parent) else {
        return fail(format!(
            "Several programs listen on port {port}, and it is not clear which one to end. End it where it was started"
        ));
    };
    if holds_us(owner.pid, std::process::id(), parent) {
        return fail(format!(
            "shed-ui itself may run in {}, so it is not ended here. End it where it was started",
            owner.server.program
        ));
    }
    if !cfg!(target_os = "macos") && !unchanged(Path::new(PROC), owner)? {
        return fail("That server is gone already");
    }
    let (ok, _, why) = git::run(home, "/bin/kill", &["-TERM", &owner.pid.to_string()])?;
    if !ok {
        return fail(why.trim());
    }
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(150));
        if !listens(home, port)? {
            return Ok(());
        }
    }
    let program = &owner.server.program;
    let left = running(dir, home)?.remove(&port).unwrap_or_default();
    if left.iter().any(|o| o.pid == owner.pid) {
        return fail(format!("{program} was asked to end, but still runs"));
    }
    fail(format!(
        "{program} ended, but port {port} is still open. Another program listens on it"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_server_ends_when_asked() {
        let home = tempfile::tempdir().unwrap();
        let app = home.path().join("app");
        std::fs::create_dir(&app).unwrap();
        let program = "use IO::Socket::INET; my $s = IO::Socket::INET->new(Listen => 1, LocalAddr => '127.0.0.1'); \
                       $| = 1; print $s->sockport, \"\\n\"; sleep 60;";
        let mut server = std::process::Command::new("/usr/bin/perl")
            .args(["-e", program])
            .current_dir(&app)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(server.stdout.take().unwrap()), &mut said).unwrap();
        let port: u16 = said.trim().parse().unwrap();
        let found = list(&app, home.path()).unwrap();
        assert_eq!(
            found.iter().map(|p| (p.port, p.here)).collect::<Vec<_>>(),
            [(port, true)]
        );
        assert!(found[0].program.starts_with("perl") && found[0].folder == "app");
        let ends = std::thread::spawn(move || server.wait().unwrap());
        stop(&app, home.path(), port).unwrap();
        assert!(!ends.join().unwrap().success());
        assert!(stop(&app, home.path(), port).is_err());
    }

    fn process(proc: &Path, pid: u32, uid: u32, folder: &Path, inode: u64) {
        let at = proc.join(pid.to_string());
        std::fs::create_dir_all(at.join("fd")).unwrap();
        let status = format!("Name:\tnode\nPPid:\t1\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n");
        std::fs::write(at.join("status"), status).unwrap();
        std::fs::write(at.join("comm"), "node\n").unwrap();
        std::os::unix::fs::symlink(folder, at.join("cwd")).unwrap();
        std::os::unix::fs::symlink(format!("socket:[{inode}]"), at.join("fd/3")).unwrap();
    }

    fn system(own: u32) -> tempfile::TempDir {
        let proc = tempfile::tempdir().unwrap();
        std::fs::create_dir(proc.path().join("net")).unwrap();
        let row = |port: u16, inode: u64| {
            format!("0: 0100007F:{port:04X} 00000000:0000 0A 00000000:00000000 00:00000000 00000000 1 0 {inode} 1\n")
        };
        let table = [row(5173, 41), row(5174, 42), row(5175, 43)].concat();
        std::fs::write(proc.path().join("net/tcp"), table).unwrap();
        process(proc.path(), own, 501, Path::new("/home/user/service"), 43);
        std::os::unix::fs::symlink(own.to_string(), proc.path().join("self")).unwrap();
        proc
    }

    #[test]
    fn only_servers_of_the_same_user_are_seen() {
        let (own, app) = (std::process::id(), Path::new("/home/user/app"));
        let proc = system(own);
        let (mine, other) = (own + 1, own + 2);
        process(proc.path(), mine, 501, app, 41);
        process(proc.path(), other, 502, app, 42);
        let found = from_proc(proc.path()).unwrap();
        assert_eq!(found.keys().copied().collect::<Vec<_>>(), [mine]);
    }

    #[test]
    fn a_list_of_programs_that_is_not_of_this_system_is_not_trusted() {
        let own = std::process::id();
        let proc = system(own + 1);
        process(proc.path(), own, 501, Path::new("/home/user/app"), 41);
        assert!(from_proc(proc.path()).is_err());
        std::fs::remove_file(proc.path().join("self")).unwrap();
        assert!(from_proc(proc.path()).is_err());
    }

    #[test]
    fn a_server_that_changed_since_it_was_chosen_is_left_alone() {
        let (own, app) = (std::process::id(), Path::new("/home/user/app"));
        let proc = system(own);
        process(proc.path(), own + 1, 501, app, 41);
        let owner = |port: u16, folder: &Path| Owner {
            pid: own + 1,
            server: Port {
                port,
                program: "node".into(),
                ..Port::default()
            },
            folder: folder.to_owned(),
        };
        let same = |owner: &Owner| unchanged(proc.path(), owner).unwrap();
        assert!(same(&owner(5173, app)));
        assert!(!same(&owner(5174, app)) && !same(&owner(5173, Path::new("/home/user/other"))));
        let status = proc.path().join((own + 1).to_string()).join("status");
        std::fs::write(status, "Uid:\t501\t0\t0\t0\n").unwrap();
        assert!(!same(&owner(5173, app)));
    }

    #[test]
    fn the_parent_is_found_in_the_same_way_on_both_systems() {
        let own = std::process::id();
        assert_eq!(asked_parent(own), Some(std::os::unix::process::parent_id()));
        assert_eq!(parent(own), asked_parent(own));
    }

    fn server_at(address: &str, port: u16, folder: &Path) -> (std::process::Child, u16) {
        std::fs::create_dir(folder).unwrap();
        let program = "use Socket; use IO::Socket::IP; my $s = IO::Socket::IP->new(Listen => 1, LocalAddr => $ARGV[0], \
                       LocalPort => $ARGV[1], V6Only => 1) or die $@; $| = 1; print $s->sockport, \"\\n\"; sleep 60;";
        let mut server = std::process::Command::new("/usr/bin/perl")
            .args(["-e", program, address, &port.to_string()])
            .current_dir(folder)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(server.stdout.take().unwrap()), &mut said).unwrap();
        (server, said.trim().parse().unwrap())
    }

    #[test]
    fn of_two_strangers_on_one_port_none_is_ended() {
        let home = tempfile::tempdir().unwrap();
        let [app, other] = ["app", "other"].map(|n| home.path().join(n));
        let (mut one, port) = server_at("127.0.0.1", 0, &app);
        let (mut two, same) = server_at("::1", port, &other);
        assert_eq!(port, same);
        let listed = list(&app, home.path()).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].here);
        let why = stop(&app, home.path(), port).unwrap_err();
        assert!(why.0.contains("Several programs"), "{why}");
        for server in [&mut one, &mut two] {
            assert_eq!(server.try_wait().unwrap(), None);
            server.kill().unwrap();
            server.wait().unwrap();
        }
    }

    #[test]
    fn one_family_has_one_head_and_a_parent_nobody_can_read_makes_it_unclear() {
        let owner = |pid: u32| Owner {
            pid,
            server: Port::default(),
            folder: PathBuf::new(),
        };
        let parents = |known: &'static [(u32, u32)]| {
            move |pid: u32| known.iter().find(|(own, _)| *own == pid).map(|(_, parent)| *parent)
        };
        let of = |pids: &[u32], known| {
            let owners: Vec<Owner> = pids.iter().map(|p| owner(*p)).collect();
            head(&owners, parents(known)).map(|o| o.pid)
        };
        assert_eq!(of(&[], &[]), None);
        assert_eq!(of(&[9], &[]), Some(9));
        let family: &[(u32, u32)] = &[(30, 20), (20, 10), (10, 1), (40, 10)];
        assert_eq!(of(&[30, 10, 40], family), Some(10));
        assert_eq!(of(&[30, 40], family), None);
        assert_eq!(of(&[10, 30], &[(10, 1), (30, 20)]), None);
        assert_eq!(of(&[10, 30], &[(30, 10)]), None);
    }

    #[test]
    fn what_shed_ui_runs_in_is_never_ended() {
        let parents = |pid: u32| [(50, 40), (40, 30), (60, 40)].iter().find(|p| p.0 == pid).map(|p| p.1);
        let spared = [30, 40, 50, 60, 70].map(|pid| holds_us(pid, 50, parents));
        assert_eq!(spared, [true; 5], "nobody could read above 30");
        let whole = |pid: u32| if pid == 30 { Some(1) } else { parents(pid) };
        let spared = [30, 40, 50, 60, 70].map(|pid| holds_us(pid, 50, whole));
        assert_eq!(spared, [true, true, true, false, false]);
        let deep = |pid: u32| Some(pid - 1);
        assert!(holds_us(7, 500, deep) && !holds_us(7, 40, |pid| (pid > 10).then_some(pid - 1).or(Some(1))));
        let above = std::os::unix::process::parent_id();
        assert!(holds_us(above, std::process::id(), parent));
    }

    #[test]
    fn a_server_does_not_take_the_shell_along_that_started_it() {
        let home = tempfile::tempdir().unwrap();
        let app = home.path().join("app");
        std::fs::create_dir(&app).unwrap();
        let server = "use IO::Socket::INET; my $s = IO::Socket::INET->new(Listen => 1, LocalAddr => \"127.0.0.1\"); \
                      $| = 1; print $s->sockport, \"\\n\"; sleep 60;";
        let line = format!("/usr/bin/perl -e '{server}'; echo the shell goes on");
        let mut shell = std::process::Command::new("sh")
            .args(["-c", &line])
            .current_dir(&app)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = std::io::BufReader::new(shell.stdout.take().unwrap());
        let mut next = || {
            let mut line = String::new();
            std::io::BufRead::read_line(&mut said, &mut line).unwrap();
            line.trim().to_owned()
        };
        let port = next().parse().unwrap();
        stop(&app, home.path(), port).unwrap();
        assert_eq!(next(), "the shell goes on");
        assert!(shell.wait().unwrap().success());
    }

    fn shares(orderly: bool) -> (tempfile::TempDir, PathBuf, std::process::Child, u16, u32) {
        let home = tempfile::tempdir().unwrap();
        let app = home.path().join("app");
        std::fs::create_dir(&app).unwrap();
        let program = "use IO::Socket::INET; my $s = IO::Socket::INET->new(Listen => 1, LocalAddr => '127.0.0.1'); \
                       my $c = fork; if (!$c) { sleep 60; exit } $| = 1; \
                       $SIG{TERM} = sub { if ($ARGV[0]) { kill 'TERM', $c; waitpid $c, 0 } exit }; \
                       print $s->sockport, \" $c\\n\"; sleep 60;";
        let mut server = std::process::Command::new("/usr/bin/perl")
            .args(["-e", program, if orderly { "1" } else { "0" }])
            .current_dir(&app)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut said = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(server.stdout.take().unwrap()), &mut said).unwrap();
        let (port, child) = said.trim().split_once(' ').unwrap();
        (home, app, server, port.parse().unwrap(), child.parse().unwrap())
    }

    #[test]
    fn of_two_that_share_a_port_the_parent_ends_and_what_is_left_is_told() {
        for orderly in [true, false] {
            let (home, app, mut server, port, child) = shares(orderly);
            assert_eq!(list(&app, home.path()).unwrap().len(), 1);
            let ends = std::thread::spawn(move || server.wait().unwrap());
            let done = stop(&app, home.path(), port);
            assert_eq!(done.is_ok(), std::net::TcpListener::bind(("127.0.0.1", port)).is_ok());
            assert_eq!(done.is_ok(), orderly, "{done:?}");
            if let Err(why) = done {
                assert!(why.0.contains("is still open"), "{why}");
                git::run(home.path(), "/bin/kill", &["-KILL", &child.to_string()]).unwrap();
            }
            ends.join().unwrap();
        }
    }

    #[test]
    fn the_table_of_linux_tells_which_sockets_listen() {
        let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   \
            0: 0100007F:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 417 1 0 100 0 0 10 0\n   \
            1: 0100007F:1435 0100007F:9C40 01 00000000:00000000 00:00000000 00000000  1000        0 418 1 0 20 4 30 10 -1\n   \
            2: 00000000000000000000000001000000:23F5 00000000000000000000000000000000:0000 0A 00000000:00000000 \
            00:00000000 00000000  1000        0 419 1 0 100 0 0 10 0\n";
        assert_eq!(sockets(table), BTreeMap::from([(417, 5173), (419, 9205)]));
    }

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
