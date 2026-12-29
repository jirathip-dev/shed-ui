use std::path::PathBuf;

/// Where the service keeps its data and finds shed.
#[derive(Debug, Clone)]
pub struct Config {
    /// What to call this computer; its own name when left out.
    pub name: Option<String>,
    /// Where agents keep their own files.
    pub home: PathBuf,
    pub data: PathBuf,
    pub shed: PathBuf,
    /// The GitHub command line.
    pub gh: PathBuf,
    /// The 1Password command line.
    pub op: PathBuf,
    /// The SSH command line.
    pub ssh: PathBuf,
    /// The browser agents use while no app is open, in place of the one that is found.
    pub browser: Option<PathBuf>,
    /// The only folder the programs for simulators and phones are taken from.
    pub bench: Option<PathBuf>,
    /// Where agents on this computer reach the service, if they can.
    pub port: Option<u16>,
    /// This program, to stand between agents and their MCP servers.
    pub relay: Option<PathBuf>,
}

impl Config {
    /// What this computer is called.
    pub fn called(&self) -> String {
        self.name.clone().unwrap_or_else(host)
    }
}

fn scutil() -> Option<String> {
    let out = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output();
    let out = out.ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn on_linux(info: &str, network: &str) -> Option<String> {
    let chosen = info.lines().find_map(|l| l.trim().strip_prefix("PRETTY_HOSTNAME="));
    let chosen = chosen.map(|n| n.trim().trim_matches(['"', '\'']).trim());
    let network = Some(network.trim()).filter(|n| *n != "localhost");
    let mut names = [chosen, network].into_iter().flatten();
    names.find(|n| !n.is_empty()).map(str::to_owned)
}

fn host() -> String {
    let name = if cfg!(target_os = "macos") {
        scutil()
    } else {
        let file = |path| std::fs::read_to_string(path).unwrap_or_default();
        on_linux(&file("/etc/machine-info"), &file("/proc/sys/kernel/hostname"))
    };
    name.map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "This computer".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_linux_computer_has_the_name_its_owner_chose_or_the_one_in_the_network() {
        let name = |info, network| on_linux(info, network).unwrap_or_default();
        let info = "CHASSIS=vm\nPRETTY_HOSTNAME=\"Build box\"\n";
        assert_eq!(name(info, "box-1\n"), "Build box");
        assert_eq!(name("PRETTY_HOSTNAME=\n", "box-1\n"), "box-1");
        assert_eq!(name("", "localhost\n"), "");
    }
}
