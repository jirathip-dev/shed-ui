use std::io::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use nix::sys::signal::SigSet;
use shed_ui_service::{Config, Hub, router};
use tokio::signal::unix::SignalKind;

const HELP: &str = "shed-ui-service [--port 7795] [--data DIR] [--shed SOCKET]

Keeps projects and threads for shed-ui and runs them on shed. It listens on this
computer only; reach it from a phone with `tailscale serve`.

shed-ui-service thread list [WORDS]
shed-ui-service thread start PROJECT PROMPT [--agent A] [--model M] [--title T]
                [--worktree] [--base BRANCH] [--full] [--wait]
shed-ui-service thread send|show|wait|stop|settle|unsettle ID [TEXT]
shed-ui-service workflow start NAME [--input JSON] [--key KEY]
shed-ui-service workflow list [--status S] [--tag T] [--subject LINK] | questions | hooks
shed-ui-service workflow show|resume|cancel RUN [--reason WHY]
shed-ui-service workflow answer RUN STEP ANSWER [--reason WHY] | withdraw RUN STEP
shed-ui-service workflow signal NAME CHANNEL [JSON] | store [KEY JSON]
shed-ui-service computer code | list | forget NAME
shed-ui-service computer link ADDRESS CODE [--access read|ask|full] [--back ADDRESS]
shed-ui-service computer ssh HOST [--access read|ask|full] [--build FILE]
shed-ui-service mcp url

PROJECT is a name, an id or a folder; `-` for none. A prompt of `-` is read from
the standard input. --json prints everything as JSON. With --wait the answer is
printed; the exit code is 1 when it failed and 2 when it waits for you.
";

struct Args {
    home: PathBuf,
    port: u16,
    data: PathBuf,
    shed: PathBuf,
}

fn parse(mut words: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let home = PathBuf::from(std::env::var("HOME").map_err(|_| "HOME is not set")?);
    let socket = std::env::var("SHED_SOCKET").map(PathBuf::from);
    let fallback = if cfg!(target_os = "macos") {
        home.join("Library/Caches/shed/shed.sock")
    } else {
        std::env::var("XDG_RUNTIME_DIR")
            .map_or_else(|_| PathBuf::from("/tmp"), PathBuf::from)
            .join("shed/shed.sock")
    };
    let mut args = Args {
        port: 7795,
        data: home.join(".shed-ui"),
        shed: socket.unwrap_or(fallback),
        home,
    };
    while let Some(word) = words.next() {
        if matches!(word.as_str(), "-h" | "--help") {
            return Ok(None);
        }
        let value = words.next().ok_or_else(|| format!("{word} needs a value"))?;
        match word.as_str() {
            "--port" => args.port = value.parse().map_err(|_| format!("{value} is not a port"))?,
            "--data" => args.data = PathBuf::from(value),
            "--shed" => args.shed = PathBuf::from(value),
            _ => return Err(format!("unknown option {word}")),
        }
    }
    Ok(Some(args))
}

fn unblock() -> Result<(), String> {
    SigSet::empty().thread_set_mask().map_err(|e| e.to_string())
}

async fn serve(args: Args) -> Result<(), String> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, args.port));
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|e| format!("{address}: {e}"))?;
    let hub = Hub::open(Config {
        home: args.home,
        data: args.data,
        shed: args.shed,
        gh: "gh".into(),
        op: "op".into(),
        ssh: "ssh".into(),
        browser: std::env::var_os("SHED_UI_BROWSER").map(PathBuf::from),
        bench: None,
        port: Some(args.port),
        relay: std::env::current_exe().ok(),
    })
    .map_err(|e| e.to_string())?;
    Arc::clone(&hub).follow();
    Arc::clone(&hub).keep();
    let mut terminate = tokio::signal::unix::signal(SignalKind::terminate()).map_err(|e| e.to_string())?;
    drop(writeln!(std::io::stdout(), "shed-ui-service on http://{address}"));
    let stop = async {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => (),
            _ = terminate.recv() => (),
        }
    };
    tokio::select! {
        done = async { axum::serve(listener, router(hub)).await } => done.map_err(|e| e.to_string()),
        () = stop => Ok(()),
    }
}

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("relay") {
        return ended(shed_ui_service::relay());
    }
    let words = || std::env::args().skip(1);
    if words()
        .next()
        .is_some_and(|w| matches!(w.as_str(), "thread" | "workflow" | "computer" | "mcp"))
    {
        let home = std::env::var("HOME").map_or_default(PathBuf::from);
        return match shed_ui_service::cli(words(), &home) {
            Ok(code) => ExitCode::from(code),
            Err(e) => ended(Err(e.0)),
        };
    }
    let done = match parse(words()) {
        Ok(None) => {
            drop(std::io::stdout().write_all(HELP.as_bytes()));
            return ExitCode::SUCCESS;
        }
        Ok(Some(args)) => unblock().and_then(|()| {
            let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
            runtime.block_on(serve(args))
        }),
        Err(e) => Err(e),
    };
    ended(done)
}

fn ended(done: Result<(), String>) -> ExitCode {
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            drop(writeln!(std::io::stderr(), "shed-ui-service: {e}"));
            ExitCode::FAILURE
        }
    }
}
