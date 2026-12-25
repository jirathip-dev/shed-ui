use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use shed_ui_forge::text;

use super::bench::Bench;
use crate::Error;

const LIMIT: Duration = Duration::from_secs(60);

const LOOK: &str = r#"
if command -v xcrun >/dev/null && xcrun simctl help >/dev/null 2>&1; then
  echo "@@ apple"
  xcrun simctl list devices available -j
fi
if command -v adb >/dev/null; then
  echo "@@ adb"
  adb devices -l
  for one in $(adb devices | awk '$2 == "device" { print $1 }'); do
    echo "@@ phone $one"
    adb -s "$one" shell getprop ro.build.version.release
    adb -s "$one" shell getprop ro.product.model
    case "$one" in emulator-*) adb -s "$one" emu avd name | head -n 1 ;; esac
  done
fi
if command -v emulator >/dev/null; then
  echo "@@ avds"
  emulator -list-avds
fi
echo "@@ node"
[ -n "$node" ] && "$node" -v
echo "@@ tools"
cat "$T/tools/ready" 2>/dev/null
exit 0
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Make {
    Apple,
    Android,
}

/// A simulator, an emulator or a phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub make: Make,
    /// Its UDID or serial, or the name of an Android virtual device that is off.
    pub id: String,
    pub name: String,
    pub system: String,
    pub on: bool,
    pub physical: bool,
    /// Why it cannot be used.
    pub trouble: Option<&'static str>,
}

/// What a computer has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stock {
    pub devices: Vec<Device>,
    pub apple: bool,
    pub adb: bool,
    pub emulator: bool,
    pub node: String,
    pub tools: String,
}

fn apple(list: &str) -> Vec<Device> {
    let all: Value = serde_json::from_str(list).unwrap_or_default();
    let mut out = Vec::new();
    for (runtime, devices) in all.get("devices").and_then(Value::as_object).into_iter().flatten() {
        let Some((_, version)) = runtime.split_once("SimRuntime.iOS-") else {
            continue;
        };
        for one in devices.as_array().into_iter().flatten() {
            out.push(Device {
                make: Make::Apple,
                id: text(one, "/udid"),
                name: text(one, "/name"),
                system: format!("iOS {}", version.replace('-', ".")),
                on: text(one, "/state") == "Booted",
                physical: false,
                trouble: None,
            });
        }
    }
    out
}

fn phone(line: &str) -> Option<Device> {
    let mut parts = line.split_whitespace();
    let (id, state) = (parts.next()?, parts.next()?);
    let model = parts.find_map(|p| p.strip_prefix("model:")).unwrap_or(id);
    Some(Device {
        make: Make::Android,
        id: id.to_owned(),
        name: model.replace('_', " "),
        system: "Android".into(),
        on: true,
        physical: !id.starts_with("emulator-"),
        trouble: match state {
            "device" => None,
            "unauthorized" => Some("Allow USB debugging on it"),
            _ => Some("It does not answer"),
        },
    })
}

impl Stock {
    fn read(said: &str) -> Self {
        let mut stock = Self::default();
        let mut avds = Vec::new();
        for part in said.split("@@ ").skip(1) {
            let (head, rest) = part.split_once('\n').unwrap_or((part, ""));
            let mut lines = rest.lines().map(str::trim);
            match head.split_once(' ').unwrap_or((head, "")) {
                ("apple", _) => {
                    stock.apple = true;
                    stock.devices.extend(apple(rest));
                }
                ("adb", _) => {
                    stock.adb = true;
                    let known = lines.filter(|l| !l.starts_with('*') && !l.starts_with("List of"));
                    stock.devices.extend(known.filter_map(phone));
                }
                ("phone", id) => {
                    let Some(one) = stock.devices.iter_mut().find(|d| d.id == id) else {
                        continue;
                    };
                    one.system = format!("Android {}", lines.next().unwrap_or_default());
                    let name = lines.next_back().filter(|n| !n.is_empty());
                    name.unwrap_or_default().clone_into(&mut one.name);
                }
                ("avds", _) => {
                    stock.emulator = true;
                    let fine = |l: &&str| !l.is_empty() && !l.contains([' ', '|']);
                    avds = lines.filter(fine).map(str::to_owned).collect();
                }
                ("node", _) => lines.next().unwrap_or_default().clone_into(&mut stock.node),
                ("tools", _) => lines.next().unwrap_or_default().clone_into(&mut stock.tools),
                _ => {}
            }
        }
        avds.retain(|name| !stock.devices.iter().any(|d| !d.physical && d.name == *name));
        stock.devices.extend(avds.into_iter().map(|name| Device {
            make: Make::Android,
            id: name.clone(),
            name,
            system: "Android".into(),
            on: false,
            physical: false,
            trouble: None,
        }));
        stock.devices.sort_by_key(|d| (!d.on, d.name.to_lowercase()));
        stock
    }

    pub fn of(bench: &Bench) -> Result<Self, Error> {
        Ok(Self::read(&bench.text(LOOK, LIMIT)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAID: &str = r#"@@ apple
{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-27-2": [
  {"udid": "A1", "name": "iPhone", "state": "Booted"}, {"udid": "A2", "name": "iPad", "state": "Shutdown"}],
 "com.apple.CoreSimulator.SimRuntime.watchOS-27-2": [{"udid": "W1", "name": "Watch", "state": "Booted"}]}}
@@ adb
* daemon started successfully
List of devices attached
emulator-5554          device product:sdk model:sdk_gphone64 device:emu64a transport_id:1
R5CT                   unauthorized transport_id:2
192.168.1.4:5555       device product:x model:Pixel_9 device:x

@@ phone emulator-5554
16
sdk_gphone64_arm64
Medium_Phone
@@ phone 192.168.1.4:5555
15
Pixel 9
@@ avds
INFO    | Storing crashdata in: /tmp/x
Medium_Phone
Tablet
@@ node
v22.23.2
@@ tools
0.1.50 0.22.0
"#;

    #[test]
    fn what_a_computer_has_is_read() {
        let stock = Stock::read(SAID);
        let seen = |d: &Device| (d.id.clone(), d.name.clone(), d.system.clone(), d.on, d.physical);
        let all: Vec<_> = stock.devices.iter().map(seen).collect();
        let one = |id: &str, name: &str, system: &str, on, physical| {
            (id.to_owned(), name.to_owned(), system.to_owned(), on, physical)
        };
        assert_eq!(
            all,
            [
                one("A1", "iPhone", "iOS 27.2", true, false),
                one("emulator-5554", "Medium_Phone", "Android 16", true, false),
                one("192.168.1.4:5555", "Pixel 9", "Android 15", true, true),
                one("R5CT", "R5CT", "Android", true, true),
                one("A2", "iPad", "iOS 27.2", false, false),
                one("Tablet", "Tablet", "Android", false, false),
            ]
        );
        assert_eq!(stock.devices[3].trouble, Some("Allow USB debugging on it"));
        assert!(stock.apple && stock.adb && stock.emulator);
        assert_eq!((&*stock.node, &*stock.tools), ("v22.23.2", "0.1.50 0.22.0"));
        assert_eq!(Stock::read("@@ node\n@@ tools\n"), Stock::default());
    }
}
