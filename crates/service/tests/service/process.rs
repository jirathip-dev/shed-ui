use crate::rig::{WAIT, fake};
use nix::sys::signal::{SigSet, Signal, kill};
use nix::unistd::Pid;
use std::io::{BufRead as _, BufReader};
use std::process::{Command as Shell, Stdio};
use std::sync::mpsc;

#[test]
fn it_stops_when_asked_even_if_started_with_signals_blocked() {
    let (shed, dir) = (fake(), tempfile::tempdir().unwrap());
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    SigSet::all().thread_block().unwrap();
    let mut service = Shell::new(env!("CARGO_BIN_EXE_shed-ui-service"))
        .args(["--port", &port.to_string(), "--data"])
        .arg(dir.path())
        .arg("--shed")
        .arg(shed.socket())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    SigSet::all().thread_unblock().unwrap();
    let mut ready = String::new();
    BufReader::new(service.stdout.take().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert!(ready.contains(&port.to_string()), "{ready}");
    let pid = Pid::from_raw(service.id().try_into().unwrap());
    let (ended, end) = mpsc::channel();
    std::thread::spawn(move || ended.send(service.wait()));
    kill(pid, Signal::SIGTERM).unwrap();
    let Ok(status) = end.recv_timeout(WAIT) else {
        kill(pid, Signal::SIGKILL).unwrap();
        panic!("the service ignored SIGTERM");
    };
    assert!(status.unwrap().success());
}
