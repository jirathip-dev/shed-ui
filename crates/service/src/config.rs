use std::path::PathBuf;

/// Where the service keeps its data and finds shed.
#[derive(Debug, Clone)]
pub struct Config {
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
