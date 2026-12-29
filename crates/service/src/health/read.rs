use std::path::Path;

use shed_ui_core::{Strain, fmt};
use shed_ui_forge::fit::Unfit;
use shed_ui_forge::git;

const LEAST_DISK: u64 = 5_000_000_000;
const SPARE: u64 = 1_000_000_000;
const CRITICAL: u32 = 4;
const LEAST_MEMORY: f64 = 5.;
const MOST_LOAD: f64 = 4.;

/// How the computer is doing. What could not be read is left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    /// Free memory, in percent.
    pub memory: Option<f64>,
    /// The system itself says that memory is critically low.
    pub pressed: bool,
    pub disk: Option<u64>,
    /// Work waiting for each processor, over five minutes.
    pub load: Option<f64>,
    /// The same over the last minute.
    pub lately: Option<f64>,
    pub processors: Option<f64>,
    /// Why its git cannot be used.
    pub git: Option<Unfit>,
}

const ROUNDS: u32 = 10;

/// Whether the git here can be used, looked at again every few minutes: somebody may repair it, or break it.
#[derive(Debug, Default)]
pub struct Fit {
    rounds: u32,
    pub git: Option<Unfit>,
}

impl Fit {
    /// Let a round pass, and look when it is time.
    pub fn round(&mut self, look: impl FnOnce() -> Option<Unfit>) {
        if self.rounds == 0 {
            self.git = look();
        }
        self.rounds = (self.rounds + 1) % ROUNDS;
    }
}

fn said(program: &str, args: &[&str]) -> String {
    let run = git::run(Path::new("/"), program, args);
    run.map_or_default(|(_, out, _)| out)
}

fn numbers(text: &str) -> Vec<f64> {
    let words = text.split(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | '%'));
    words.filter_map(|w| w.parse().ok()).collect()
}

fn free_disk(df: &str) -> Option<u64> {
    let fields: Vec<&str> = df.lines().nth(1)?.split_whitespace().collect();
    let percent = fields.iter().position(|f| f.ends_with('%'))?;
    let blocks: u64 = fields.get(percent.checked_sub(1)?)?.parse().ok()?;
    blocks.checked_mul(1_024)
}

fn each(waiting: &[f64], at: usize, processors: Option<f64>) -> Option<f64> {
    Some(waiting.get(at)? / processors?)
}

fn mac(sysctl: &str, pressure: &str) -> Reading {
    let mut lines = sysctl.lines();
    let level = lines.next().and_then(|l| l.trim().parse::<u32>().ok());
    let waiting = lines.next().map_or_default(numbers);
    let processors = lines.next().and_then(|l| l.trim().parse::<f64>().ok());
    let processors = processors.filter(|p| *p > 0.);
    let free = pressure.lines().find(|l| l.contains("free percentage"));
    Reading {
        memory: free.and_then(|l| numbers(l).first().copied()),
        pressed: level.is_some_and(|l| l >= CRITICAL),
        disk: None,
        load: each(&waiting, 1, processors),
        lately: each(&waiting, 0, processors),
        processors,
        git: None,
    }
}

fn linux(meminfo: &str, loadavg: &str, processors: f64) -> Reading {
    let field = |name: &str| {
        let line = meminfo.lines().find(|l| l.starts_with(name))?;
        numbers(line).first().copied()
    };
    let memory = field("MemAvailable:").zip(field("MemTotal:").filter(|t| *t > 0.));
    let memory = memory.map(|(free, total)| free / total * 100.);
    Reading {
        memory,
        pressed: memory.is_some_and(|m| m < LEAST_MEMORY),
        disk: None,
        load: each(&numbers(loadavg), 1, Some(processors)),
        lately: each(&numbers(loadavg), 0, Some(processors)),
        processors: Some(processors),
        git: None,
    }
}

/// Whether a disk with so much free space is almost full. One that was needs a bit more to be fine again.
pub const fn almost_full(free: u64, was: bool) -> bool {
    free < LEAST_DISK + if was { SPARE } else { 0 }
}

impl Reading {
    /// Ask the system.
    pub fn now(data: &Path) -> Self {
        let reading = if cfg!(target_os = "macos") {
            let names = [
                "-n",
                "kern.memorystatus_vm_pressure_level",
                "vm.loadavg",
                "hw.logicalcpu",
            ];
            mac(
                &said("/usr/sbin/sysctl", &names),
                &said("/usr/bin/memory_pressure", &["-Q"]),
            )
        } else {
            let file = |path| std::fs::read_to_string(path).unwrap_or_default();
            let processors = std::thread::available_parallelism().map_or(1, usize::from);
            let processors = u32::try_from(processors).map_or(1., f64::from);
            linux(&file("/proc/meminfo"), &file("/proc/loadavg"), processors)
        };
        Self {
            disk: free_disk(&said("df", &["-Pk", &data.display().to_string()])),
            ..reading
        }
    }

    /// The same with why its git cannot be used.
    #[must_use]
    pub fn with_git(self, git: &Option<Unfit>) -> Self {
        Self {
            git: git.clone(),
            ..self
        }
    }

    /// The work waiting for each processor, when it is more than the computer can do at once.
    #[must_use]
    pub fn too_much(&self) -> Option<f64> {
        self.load.filter(|l| *l > MOST_LOAD)
    }

    /// What the person should know about. A computer that is only busy says nothing.
    #[must_use]
    pub fn strains(&self) -> Vec<Strain> {
        let strain = |id: &str, text: &str, about: String| Strain {
            id: id.into(),
            text: text.into(),
            about,
        };
        let memory = self.pressed.then(|| {
            let free = self.memory.map_or_default(|m| format!("{m:.0}% is free. "));
            strain(
                "memory",
                "Low on memory",
                format!("{free}Agents may be slow or be ended"),
            )
        });
        let disk = self.disk.filter(|free| almost_full(*free, false)).map(|free| {
            strain(
                "disk",
                "Almost out of disk space",
                format!("{} left where threads and worktrees are kept", fmt::size(free)),
            )
        });
        let git = self
            .git
            .clone()
            .map(|unfit| strain("git", "Git does not work here", unfit.why));
        [memory, disk, git].into_iter().flatten().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_systems_are_read() {
        let pressure = "The system has 17179869184\nSystem-wide memory free percentage: 74%\n";
        let mac = mac("4\n{ 3.86 40.00 6.26 }\n10\n", pressure);
        assert_eq!((mac.memory, mac.pressed, mac.load), (Some(74.), true, Some(4.)));
        let memory = "MemTotal:       1000 kB\nMemFree:  10 kB\nMemAvailable:     40 kB\n";
        let linux = linux(memory, "1.00 8.00 3.00 1/200 5", 4.);
        assert_eq!(
            (mac.lately, mac.processors, linux.lately),
            (Some(0.386), Some(10.), Some(0.25))
        );
        assert_eq!((linux.memory, linux.pressed, linux.load), (Some(4.), true, Some(2.)));
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/a b 100 90 7 90% /x\n";
        assert_eq!(free_disk(df), Some(7_168));
        assert_eq!(free_disk(""), None);
    }

    #[test]
    fn only_trouble_is_a_strain() {
        let calm = Reading {
            memory: Some(10.),
            pressed: false,
            disk: Some(LEAST_DISK),
            load: Some(MOST_LOAD),
            ..Reading::default()
        };
        assert_eq!(calm.too_much(), None);
        assert!(calm.strains().is_empty() && Reading::default().strains().is_empty());
        let bad = Reading {
            pressed: true,
            disk: Some(1_000_000_000),
            load: Some(9.),
            git: Some(Unfit::default()),
            ..calm
        };
        let all = bad.strains();
        assert_eq!(
            all.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["memory", "disk", "git"]
        );
        assert_eq!(bad.too_much(), Some(9.));
        assert_eq!(all[1].about, "1.0 GB left where threads and worktrees are kept");
    }

    #[test]
    fn a_disk_that_was_almost_full_needs_a_bit_more_space_to_be_fine_again() {
        let full = |free, was| almost_full(free, was);
        assert!(full(LEAST_DISK - 1, false) && !full(LEAST_DISK, false));
        assert!(full(LEAST_DISK, true) && !full(LEAST_DISK + SPARE, true));
    }

    #[test]
    fn git_is_looked_at_again_so_that_a_repair_and_a_new_fault_are_seen() {
        let mut fit = Fit::default();
        let mut look = |found: Option<Unfit>| {
            let mut asked = 0;
            for _ in 0..ROUNDS {
                fit.round(|| {
                    asked += 1;
                    found.clone()
                });
            }
            (asked, fit.git.is_some())
        };
        assert_eq!(look(Some(Unfit::default())), (1, true));
        assert_eq!(look(None), (1, false));
        assert_eq!(look(Some(Unfit::default())), (1, true));
    }

    #[test]
    fn this_computer_can_be_read() {
        let reading = Reading::now(&std::env::temp_dir());
        assert!(reading.disk.is_some() && reading.load.is_some() && reading.memory.is_some());
    }
}
