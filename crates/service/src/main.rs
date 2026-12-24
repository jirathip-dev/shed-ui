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
";

struct Args {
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
        data: args.data,
        shed: args.shed,
        gh: "gh".into(),
        port: Some(args.port),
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
    let done = match parse(std::env::args().skip(1)) {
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
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            drop(writeln!(std::io::stderr(), "shed-ui-service: {e}"));
            ExitCode::FAILURE
        }
    }
}
