mod bench;
mod dials;
mod film;
mod list;
mod touch;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shed_ui_core::{Glass, Touch};

use bench::{Bench, word};
pub use dials::{Dial, Looks, RIGHTS, Turn, dials};
pub use film::{Film, Films, Next};
pub use list::{Device, Make, Stock};

use crate::hub::Hub;
use crate::{Error, fail};

const OPEN: &str = "devices-open";
const HOSTS: &str = "device-hosts";
const USED: &str = "devices-on";
const BOOTS: Duration = Duration::from_mins(5);
const GETS: Duration = Duration::from_mins(10);
const QUICK: Duration = Duration::from_secs(30);
const WORKS: Duration = Duration::from_mins(6);
const SAYS: usize = 40_000;

/// The helpers for simulators and phones, in the versions this code knows.
pub const TOOLS: &str = "0.1.50 0.22.0";

const GET: &str = r#"
[ -n "$node" ] || { echo "Install Node.js 22.12 or newer there first" >&2; exit 1; }
mkdir -p "$T" && rm -rf "$T/new" && mkdir "$T/new" && cd "$T/new" || exit 1
echo '{"private": true}' >package.json
npm install --no-audit --no-fund --ignore-scripts --loglevel=error --save-exact "serve-sim@$1" "agent-device@$2" || exit 1
echo "$1 $2" >ready
rm -rf "$T/tools" && cd "$T" && mv new tools
"#;

const DROP: &str = r#"
[ -d "$T/tools" ] || exit 0
agent_device daemon stop --clean >/dev/null 2>&1
command -v xcrun >/dev/null && serve_sim --kill >/dev/null 2>&1
exit 0
"#;

const NOT_THERE: [&str; 12] = [
    "connect",
    "disconnect",
    "connection",
    "auth",
    "daemon",
    "device",
    "devices",
    "mcp",
    "plugins",
    "proxy",
    "web",
    "shutdown",
];

const NOT_HIS: [&str; 14] = [
    "--platform",
    "--device",
    "--udid",
    "--serial",
    "--session",
    "--config",
    "--remote-config",
    "--state-dir",
    "--provider",
    "--target",
    "--ios-simulator-device-set",
    "--android-device-allowlist",
    "--daemon-base-url",
    "--daemon-auth-token",
];

/// A device beside a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    pub slot: String,
    pub thread: String,
    /// The SSH address of its computer; empty for this one.
    pub host: String,
    pub make: Make,
    pub id: String,
    pub name: String,
    pub system: String,
    pub physical: bool,
}

/// The size of the last picture of each device.
#[derive(Clone, Default)]
pub struct Sizes(Arc<Mutex<BTreeMap<String, (u32, u32)>>>);

impl Sizes {
    fn keep(&self, slot: &str, png: &[u8]) {
        let side = |at: usize| Some(u32::from_be_bytes(png.get(at..at + 4)?.try_into().ok()?));
        if let (Some(wide), Some(high)) = (side(16), side(20)) {
            let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            all.insert(slot.to_owned(), (wide, high));
        }
    }

    fn of(&self, slot: &str) -> Option<(u32, u32)> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(slot).copied()
    }
}

/// Where a device is, for a person.
pub fn place(host: &str) -> &str {
    if host.is_empty() { "this computer" } else { host }
}

fn still(bench: &Bench, one: &Opened, sizes: &Sizes) -> Result<Vec<u8>, Error> {
    let id = word(&one.id);
    let ask = match one.make {
        Make::Apple => format!("xcrun simctl io {id} screenshot --type=jpeg -"),
        Make::Android => format!("adb -s {id} exec-out screencap -p"),
    };
    let bytes = bench.run(&ask, QUICK)?;
    if bytes.is_empty() {
        return fail("The device gave no picture");
    }
    if one.make == Make::Android {
        sizes.keep(&one.slot, &bytes);
    }
    Ok(bytes)
}

fn boot(device: &Device) -> String {
    let id = word(&device.id);
    match device.make {
        Make::Apple => format!("xcrun simctl bootstatus {id} -b >&2 && echo {id}"),
        Make::Android => format!(
            r#"
log="$T/emulator.log"
mkdir -p "$T"
(trap "" HUP; exec emulator -avd {id} -no-window -no-audio -no-boot-anim) >"$log" 2>&1 </dev/null &
pid=$!
n=0
while [ $n -lt 120 ]; do
  kill -0 $pid 2>/dev/null || {{ tail -n 1 "$log" >&2; exit 1; }}
  for one in $(adb devices | awk '/^emulator-/ {{ print $1 }}'); do
    [ "$(adb -s "$one" emu avd name 2>/dev/null | head -n 1 | tr -d '\r')" = {id} ] || continue
    [ "$(adb -s "$one" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ] && echo "$one" && exit 0
  done
  n=$((n + 1))
  sleep 2
done
echo "The emulator did not start in time" >&2
exit 1"#
        ),
    }
}

impl Hub {
    pub fn devices_on(&self) -> bool {
        self.world().db.get(USED).ok().flatten().unwrap_or_default()
    }

    /// Let simulators and phones be used, or stop the helpers.
    pub fn use_devices(&self, on: bool) -> Result<(), Error> {
        self.world().db.set(USED, &on)?;
        if !on {
            for one in self.devices_beside() {
                self.close_device(&one.slot, false)?;
            }
            for host in self.device_hosts() {
                self.bench(&host).run(DROP, QUICK).ok();
            }
        }
        Ok(())
    }

    fn bench(&self, host: &str) -> Bench {
        Bench {
            host: host.to_owned(),
            ssh: self.config.ssh.clone(),
            folder: self.config.data.join("devices"),
            only: self.config.bench.clone(),
        }
    }

    /// The computers with devices, this one first.
    pub fn device_hosts(&self) -> Vec<String> {
        let more: Vec<String> = self.world().db.get(HOSTS).ok().flatten().unwrap_or_default();
        std::iter::once(String::new()).chain(more).collect()
    }

    pub fn add_device_host(&self, host: &str) -> Result<Stock, Error> {
        let host = host.trim();
        let mut all = self.device_hosts();
        if host.is_empty() || all.iter().any(|h| h == host) {
            return fail("That computer is there already");
        }
        let stock = Stock::of(&self.bench(host))?;
        all.push(host.to_owned());
        all.retain(|h| !h.is_empty());
        self.world().db.set(HOSTS, &all)?;
        Ok(stock)
    }

    pub fn drop_device_host(&self, host: &str) -> Result<(), Error> {
        for one in self.devices_beside().into_iter().filter(|o| o.host == host) {
            self.close_device(&one.slot, false)?;
        }
        self.bench(host).run(DROP, QUICK).ok();
        let mut all = self.device_hosts();
        all.retain(|h| !h.is_empty() && h != host);
        self.world().db.set(HOSTS, &all)
    }

    /// Fetch the helpers for a computer.
    pub fn get_device_tools(&self, host: &str) -> Result<(), Error> {
        let bench = self.bench(host);
        bench.run(DROP, QUICK).ok();
        bench.run(&format!("set -- {TOOLS}\n{GET}"), GETS).map(drop)
    }

    /// What every computer has, or why it does not say.
    pub fn stocks(&self) -> Vec<(String, Result<Stock, Error>)> {
        let hosts = self.device_hosts();
        std::thread::scope(|scope| {
            let look = |host: String| {
                let bench = self.bench(&host);
                (host, scope.spawn(move || Stock::of(&bench)))
            };
            let all: Vec<_> = hosts.into_iter().map(look).collect();
            let join = |(host, work): (String, std::thread::ScopedJoinHandle<'_, _>)| {
                (host, work.join().unwrap_or_else(|_| fail("The look there failed")))
            };
            all.into_iter().map(join).collect()
        })
    }

    pub fn devices_beside(&self) -> Vec<Opened> {
        self.world().db.get(OPEN).ok().flatten().unwrap_or_default()
    }

    pub fn device_beside(&self, slot: &str) -> Result<Opened, Error> {
        let found = self.devices_beside().into_iter().find(|o| o.slot == slot);
        found.ok_or_else(|| Error("That device is no longer open".into()))
    }

    /// Find a device by its id or its name.
    pub fn find_device(&self, host: &str, wanted: &str) -> Result<Device, Error> {
        if !self.devices_on() {
            return fail(
                "Simulators and phones are off. The person turns them on under Settings, More, Simulators and phones",
            );
        }
        if !self.device_hosts().iter().any(|h| h == host) {
            return fail("There is no such computer");
        }
        let all = Stock::of(&self.bench(host))?.devices;
        let named = |d: &&Device| d.name.eq_ignore_ascii_case(wanted);
        let found = all.iter().find(|d| d.id == wanted).or_else(|| all.iter().find(named));
        let found = found
            .cloned()
            .ok_or_else(|| Error(format!("There is no device called {wanted}")))?;
        found.trouble.map_or(Ok(found), fail)
    }

    /// Start a device when it is off. Its id, which may be new.
    pub fn boot_device(&self, host: &str, device: &Device) -> Result<String, Error> {
        if device.on {
            return Ok(device.id.clone());
        }
        let said = self.bench(host).text(&boot(device), BOOTS)?;
        Ok(said.lines().last().unwrap_or(&device.id).trim().to_owned())
    }

    /// Show a device beside a thread, and start it when it is off.
    pub fn open_device(&self, thread: &str, host: &str, device: &Device) -> Result<Opened, Error> {
        let id = self.boot_device(host, device)?;
        let same = |o: &&Opened| o.thread == thread && o.host == host && o.id == id;
        if let Some(known) = self.devices_beside().iter().find(same) {
            return Ok(known.clone());
        }
        if device.make == Make::Apple {
            let hand = format!("serve_sim --detach -q {}", word(&id));
            self.bench(host).run(&hand, QUICK).ok();
        }
        if !host.is_empty() {
            crate::far::warm(&self.config.ssh, host).ok();
        }
        let new = Opened {
            slot: crate::auth::new_id()?,
            thread: thread.to_owned(),
            host: host.to_owned(),
            make: device.make,
            id,
            name: device.name.clone(),
            system: device.system.clone(),
            physical: device.physical,
        };
        self.with_opened(|all| all.push(new.clone()))?;
        self.renew_glass(thread);
        Ok(new)
    }

    fn with_opened(&self, change: impl FnOnce(&mut Vec<Opened>)) -> Result<(), Error> {
        let world = self.world();
        let mut all = world.db.get(OPEN)?.unwrap_or_default();
        change(&mut all);
        world.db.set(OPEN, &all)
    }

    /// Take a device away from its thread, and turn it off when asked to.
    pub fn close_device(&self, slot: &str, off: bool) -> Result<(), Error> {
        let one = self.device_beside(slot)?;
        if off {
            self.turn_device(&one, Turn::Off)?;
        }
        let gone = |o: &Opened| o.slot == slot || (off && o.id == one.id && o.host == one.host);
        let threads: Vec<String> = self
            .devices_beside()
            .into_iter()
            .filter(gone)
            .map(|o| o.thread)
            .collect();
        for other in self.devices_beside().iter().filter(|o| gone(o)) {
            self.films.stop(&other.slot);
        }
        self.with_opened(|all| all.retain(|o| !gone(o)))?;
        let end = format!("agent_device close --session {} >/dev/null 2>&1; exit 0", session(slot));
        let bench = self.bench(&one.host);
        std::thread::spawn(move || bench.run(&end, QUICK).ok());
        for thread in threads {
            self.renew_glass(&thread);
        }
        Ok(())
    }

    pub fn turn_device(&self, one: &Opened, turn: Turn<'_>) -> Result<(), Error> {
        dials::change(&self.bench(&one.host), one.make, &one.id, turn)
    }

    /// Turn off a device that is open nowhere.
    pub fn stop_device(&self, host: &str, device: &Device) -> Result<(), Error> {
        if let Some(open) = self
            .devices_beside()
            .iter()
            .find(|o| o.host == host && o.id == device.id)
        {
            return self.close_device(&open.slot, true);
        }
        dials::change(&self.bench(host), device.make, &device.id, Turn::Off)
    }

    pub fn device_looks(&self, one: &Opened) -> Result<Looks, Error> {
        Looks::of(&self.bench(&one.host), one.make, &one.id)
    }

    /// The devices beside a thread, the one opened last first.
    pub fn device_glasses(&self, thread: &str) -> Vec<Glass> {
        let all = self.devices_beside().into_iter().filter(|o| o.thread == thread);
        let glass = |o: Opened| Glass {
            id: format!("device/{}", o.slot),
            about: format!("{}, {}", o.name, o.system),
            name: o.name,
            buttons: touch::buttons(o.make).iter().map(|b| (*b).to_owned()).collect(),
            place: Some(format!("phone/{}", o.slot)),
        };
        all.rev().map(glass).collect()
    }

    pub fn device_picture(&self, slot: &str) -> Result<Vec<u8>, Error> {
        let one = self.device_beside(slot)?;
        still(&self.bench(&one.host), &one, &self.sizes)
    }

    pub fn touch_device(&self, slot: &str, how: &Touch) -> Result<(), Error> {
        let one = self.device_beside(slot)?;
        if one.make == Make::Android && self.sizes.of(slot).is_none() {
            self.device_picture(slot)?;
        }
        let script = touch::script(one.make, &one.id, how, self.sizes.of(slot).unwrap_or((1, 1)))?;
        self.bench(&one.host).run(&script, WORKS)?;
        if one.make == Make::Apple && matches!(how, Touch::Press { key } if touch::turns(key)) {
            self.films.stop(slot);
        }
        Ok(())
    }

    /// Have the helper for agents do something with a device.
    pub fn drive_device(&self, one: &Opened, given: &[String]) -> Result<String, Error> {
        let first = given.iter().find(|a| !a.starts_with('-')).map_or("", String::as_str);
        let flag = |a: &String| NOT_HIS.contains(&a.split('=').next().unwrap_or(a));
        if NOT_THERE.contains(&first) || given.iter().any(flag) {
            return fail(
                "The device is chosen already. Leave out what chooses one, and use the device tools for the rest",
            );
        }
        let words: Vec<String> = given.iter().map(|a| word(a)).collect();
        let on = match one.make {
            Make::Apple => format!("--platform ios --udid {}", word(&one.id)),
            Make::Android => format!("--platform android --serial {}", word(&one.id)),
        };
        let folder = self.world().thread(&one.thread).ok().map(|t| t.cwd.clone());
        let enter = folder.filter(|_| one.host.is_empty());
        let enter = enter.map_or_else(String::new, |f| format!("cd {} || exit 1\n", word(&f)));
        let script = format!(
            "{enter}agent_device {} {on} --session {} 2>&1\nexit 0",
            words.join(" "),
            session(&one.slot)
        );
        let said = self.bench(&one.host).text(&script, WORKS)?;
        Ok(said.chars().take(SAYS).collect())
    }
}

fn session(slot: &str) -> String {
    format!("shed-ui-{slot}")
}
