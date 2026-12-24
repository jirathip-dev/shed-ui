use std::io::Read as _;
use std::net::{SocketAddr, TcpStream};
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::base::prefs::folder;

const LABEL: &str = "dev.shed.ui.service";

pub fn port() -> u16 {
    std::env::var("SHED_UI_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(7795)
}

pub fn url() -> String {
    format!("http://127.0.0.1:{}", port())
}

fn up() -> bool {
    let at = SocketAddr::from(([127, 0, 0, 1], port()));
    TcpStream::connect_timeout(&at, Duration::from_millis(300)).is_ok()
}

fn binary() -> Result<PathBuf, String> {
    let here = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = here.with_file_name("shed-ui-service");
    if path.is_file() {
        Ok(path)
    } else {
        Err(format!("{} is missing", path.display()))
    }
}

pub(crate) fn ensure() -> Result<String, String> {
    if !up() {
        let mut child = Command::new(binary()?)
            .arg("--port")
            .arg(port().to_string())
            .arg("--data")
            .arg(folder())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .map_err(|e| format!("The service did not start: {e}"))?;
        let end = Instant::now() + Duration::from_secs(10);
        while !up() {
            if let Ok(Some(_)) = child.try_wait() {
                let mut why = String::new();
                if let Some(mut err) = child.stderr.take() {
                    err.read_to_string(&mut why).ok();
                }
                return Err(format!("The service stopped: {}", why.trim()));
            }
            if Instant::now() > end {
                return Err("The service took too long to start".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let token = std::fs::read_to_string(folder().join("token"));
    token
        .map(|t| t.trim().to_owned())
        .map_err(|_| format!("Another program is using port {}", port()))
}

fn agent_file() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    home.join("Library/LaunchAgents").join(format!("{LABEL}.plist"))
}

pub(crate) fn starts_at_login() -> bool {
    agent_file().is_file()
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub(crate) fn start_at_login(on: bool) -> Result<(), String> {
    let file = agent_file();
    if !on {
        return std::fs::remove_file(file).map_err(|e| e.to_string());
    }
    let words = [
        binary()?.display().to_string(),
        "--port".into(),
        port().to_string(),
        "--data".into(),
        folder().display().to_string(),
    ];
    let words = words.map(|w| format!("<string>{}</string>", escape(&w))).concat();
    let path = escape(&std::env::var("PATH").unwrap_or_default());
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict>\
         <key>Label</key><string>{LABEL}</string><key>ProgramArguments</key><array>{words}</array>\
         <key>EnvironmentVariables</key><dict><key>PATH</key><string>{path}</string></dict>\
         <key>RunAtLoad</key><true/></dict></plist>\n"
    );
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(file, plist).map_err(|e| e.to_string())
}
