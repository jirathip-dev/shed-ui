use std::sync::Arc;

use shed_ui_core::{Action, Block, Glyph, Input, Outcome, Page, Row, Tone};

use super::{Args, Doors, details, done, empty, go, joined, line, long, section, sure, switch, unknown};
use crate::device::{Device, Looks, Make, Opened, RIGHTS, Stock, TOOLS, Turn, dials, place};
use crate::hub::Hub;
use crate::{Error, fail};

pub(super) const ENTRY: Doors = Doors {
    shows: &[
        ("phones", |hub, rest| Ok(hub.phones_page(rest))),
        ("phone", |hub, rest| hub.phone_page(rest)),
    ],
    acts: &[("phone", Hub::phone_act)],
};

const ABOUT: &str = "Have a simulator, an emulator or an Android phone beside a thread, and let its agent use it.";

fn device_row(host: &str, device: &Device, thread: &str) -> Row {
    let kind = match (device.make, device.physical) {
        (_, true) => "Phone",
        (Make::Apple, _) => "Simulator",
        (Make::Android, _) => "Emulator",
    };
    let row = Row::new(Glyph::Phone, &device.name).about(joined([kind.to_owned(), device.system.clone()]));
    if let Some(trouble) = device.trouble {
        return row.tag(trouble, Tone::Warn);
    }
    let act = |name: &str, verb: &str| {
        let act = Action::new(name, format!("phone.{verb}"));
        act.arg("host", host).arg("id", &device.id)
    };
    let mut row = if device.on { row.tag("On", Tone::Good) } else { row };
    if !thread.is_empty() {
        let name = if device.on { "Open" } else { "Start and open" };
        row = row.act(act(name, "show").arg("thread", thread).tone(Tone::Good));
    } else if !device.on {
        row = row.act(act("Start", "start"));
    }
    if device.on && !device.physical {
        row = row.act(act("Turn off", "stop").confirm("Turn this device off? What is not saved in it is lost."));
    }
    row
}

fn tools(host: &str, stock: &Stock) -> Vec<Block> {
    let get = |name: &str| Action::new(name, "phone.get").arg("host", host);
    let helpers = Row::new(Glyph::Terminal, "Helpers for touch and agents");
    let helpers = if stock.node.is_empty() {
        helpers
            .about("They need Node.js 22.12 or newer")
            .tag("Missing", Tone::Warn)
    } else if stock.tools == TOOLS {
        helpers.tag("Ready", Tone::Good)
    } else {
        let name = if stock.tools.is_empty() { "Get them" } else { "Update" };
        helpers.about("About 50 MB").act(get(name).tone(Tone::Good))
    };
    let has = |there: bool, name: &str, about: &str| {
        let row = Row::new(Glyph::Phone, name);
        if there {
            row.tag("Ready", Tone::Good)
        } else {
            row.about(about).tag("Missing", Tone::Plain)
        }
    };
    let rows = [
        has(stock.apple, "iPhone and iPad simulators", "They need a Mac with Xcode"),
        has(stock.adb, "Android phones", "They need the SDK Platform-Tools"),
        has(
            stock.emulator,
            "Android emulators",
            "They need the Android Emulator and a virtual device made in Android Studio",
        ),
        helpers,
    ];
    rows.into_iter().map(Into::into).collect()
}

fn dial_rows(one: &Opened, looks: &Looks) -> Vec<Block> {
    let row = |d: &crate::device::Dial| {
        let now = looks.now.get(d.key)?;
        let known = d.values.iter().find(|v| v.0 == now);
        let all = d.values.iter().map(|(id, name)| ((*id).to_owned(), (*name).to_owned()));
        let choice = Input::choice("value", d.name, all.collect::<Vec<_>>()).value(now.clone());
        let change = Action::new("Change…", "phone.set")
            .arg("slot", &one.slot)
            .arg("key", d.key);
        let row = Row::new(Glyph::None, d.name).side(known.map_or(now.as_str(), |v| v.1));
        Some(row.act(change.input(choice)).into())
    };
    dials(one.make).iter().filter_map(row).collect()
}

fn more_rows(one: &Opened, looks: &Looks) -> Vec<Block> {
    let act = |name: &str, verb: &str| Action::new(name, format!("phone.{verb}")).arg("slot", &one.slot);
    let app = || {
        if looks.apps.is_empty() {
            line("app", "Its id").hint("com.example.app").value(looks.front.clone())
        } else {
            Input::choice("app", "App", looks.apps.clone())
        }
    };
    let rights = RIGHTS.iter().filter(|r| one.make == Make::Apple || !r.2.is_empty());
    let rights: Vec<_> = rights.map(|r| (r.0.to_owned(), r.1.to_owned())).collect();
    let mut rows = vec![
        Row::new(Glyph::None, "Web address or link").act(act("Open…", "visit").input(line("url", "Address"))),
        Row::new(Glyph::None, "App")
            .about(looks.front.clone())
            .act(act("Start…", "launch").input(app()))
            .act(act("Stop…", "end").input(app())),
        Row::new(Glyph::None, "Permission of an app").act(
            act("Change…", "right")
                .input(app())
                .input(Input::choice("right", "Permission", rights))
                .input(switch("give", "Allowed", true)),
        ),
    ];
    if !one.physical {
        let there = act("Set…", "place").input(line("at", "Latitude, longitude").hint("13.7563, 100.5018"));
        let row = Row::new(Glyph::None, "Location").act(there);
        rows.push(if one.make == Make::Apple {
            row.act(act("Clear", "place"))
        } else {
            row
        });
    }
    if one.make == Make::Apple {
        let push = act("Send…", "push").input(app()).input(line("text", "Text"));
        rows.push(Row::new(Glyph::None, "Test notification").act(push));
    }
    if one.name.contains("Duo") {
        let folds = [("0", "Closed"), ("130", "Half open"), ("180", "Open")];
        let folds = folds.map(|(id, name)| (id.to_owned(), name.to_owned()));
        let fold = act("Fold…", "fold").input(Input::choice("angle", "Hinge", folds));
        rows.push(Row::new(Glyph::None, "Hinge").act(fold));
    }
    rows.into_iter().map(Into::into).collect()
}

impl Hub {
    pub(super) fn phones_page(&self, thread: &str) -> Page {
        let on = self.devices_on();
        let turn = Action::new(if on { "Turn off" } else { "Turn on" }, "phone.use").arg("on", (!on).to_string());
        let head = Row::new(Glyph::Phone, "Use simulators and phones").side(if on { "On" } else { "Off" });
        let mut blocks: Vec<Block> = vec![head.act(turn).into()];
        for (host, stock) in if on { self.stocks() } else { Vec::new() } {
            blocks.push(section(if host.is_empty() { "This computer" } else { &host }, ""));
            match &stock {
                Err(e) => blocks.push(empty(e.0.clone())),
                Ok(stock) => {
                    blocks.extend(stock.devices.iter().map(|d| device_row(&host, d, thread).into()));
                    if stock.devices.is_empty() {
                        blocks.push(empty("No device yet"));
                    }
                    blocks.extend(tools(&host, stock));
                }
            }
            if !host.is_empty() {
                let forget = sure(
                    "Forget",
                    "phone.forget",
                    "Forget this computer? Its devices stay as they are.",
                );
                let row = Row::new(Glyph::Machine, "Reached over SSH");
                blocks.push(row.act(forget.arg("host", &host)).into());
            }
        }
        if on {
            let add = Action::new("Add…", "phone.host").input(line("host", "SSH address").hint("user@host"));
            blocks.push(section("More", ""));
            blocks.push(
                Row::new(Glyph::Machine, "Another computer with devices")
                    .about("A Mac with Xcode or a computer with the Android SDK, over SSH with a key")
                    .act(add)
                    .into(),
            );
            blocks.push(
                Row::new(Glyph::Agent, "What agents may use")
                    .about("Devices is one of the tools shed-ui gives them")
                    .to("tools")
                    .into(),
            );
            let named = TOOLS.split(' ').zip(["serve-sim", "agent-device"]);
            let named: Vec<String> = named.map(|(version, name)| format!("{name} {version}")).collect();
            blocks.extend(details(vec![long("Helpers, from npm", named.join(", "))]));
        }
        Page {
            title: "Simulators and phones".into(),
            about: ABOUT.into(),
            blocks,
            refresh: 15,
            ..Page::default()
        }
    }

    pub(super) fn phone_page(&self, slot: &str) -> Result<Page, Error> {
        let one = self.device_beside(slot)?;
        let looks = self.device_looks(&one)?;
        let mut actions = vec![Action::new("Close", "phone.close").arg("slot", slot)];
        if !one.physical {
            let off = "Turn this device off? What is not saved in it is lost.";
            actions.push(
                sure("Turn off", "phone.close", off)
                    .arg("slot", slot)
                    .arg("off", "true"),
            );
        }
        let mut blocks = vec![section("Settings", "")];
        blocks.extend(dial_rows(&one, &looks));
        blocks.push(section("Do", ""));
        blocks.extend(more_rows(&one, &looks));
        Ok(Page {
            title: one.name.clone(),
            about: joined([one.system.clone(), format!("on {}", place(&one.host))]),
            back: Some(format!("phones/{}", one.thread)),
            actions,
            blocks,
            ..Page::default()
        })
    }

    pub(super) fn phone_act(self: &Arc<Self>, verb: &str, args: &Args) -> Result<Outcome, Error> {
        let host = args.get("host");
        match verb {
            "use" => self.use_devices(args.on("on"))?,
            "get" => {
                self.get_device_tools(host)?;
                return Ok(done("The helpers are ready"));
            }
            "host" => {
                let stock = self.add_device_host(args.need("host")?)?;
                return Ok(done(format!("{} devices there", stock.devices.len())));
            }
            "forget" => self.drop_device_host(args.need("host")?)?,
            "show" => {
                let thread = args.need("thread")?;
                let device = self.find_device(host, args.need("id")?)?;
                self.open_device(thread, host, &device)?;
                return Ok(Outcome {
                    text: Some(format!("{} is under Live", device.name)),
                    thread: Some(thread.to_owned()),
                    ..Outcome::default()
                });
            }
            "start" => {
                let device = self.find_device(host, args.need("id")?)?;
                self.boot_device(host, &device)?;
            }
            "stop" => {
                let device = self.find_device(host, args.need("id")?)?;
                self.stop_device(host, &device)?;
            }
            "close" => {
                let one = self.device_beside(args.need("slot")?)?;
                self.close_device(&one.slot, args.on("off"))?;
                return Ok(go(format!("phones/{}", one.thread)));
            }
            verb => self.turn_from(verb, args)?,
        }
        Ok(Outcome::default())
    }

    fn turn_from(&self, verb: &str, args: &Args) -> Result<(), Error> {
        let one = self.device_beside(args.need("slot")?)?;
        let turn = match verb {
            "set" => Turn::Dial {
                key: args.need("key")?,
                value: args.need("value")?,
            },
            "visit" => Turn::Visit { url: args.need("url")? },
            "launch" => Turn::Start { app: args.need("app")? },
            "end" => Turn::Stop { app: args.need("app")? },
            "push" => Turn::Push {
                app: args.need("app")?,
                text: args.need("text")?,
            },
            "right" => Turn::Right {
                app: args.need("app")?,
                right: args.need("right")?,
                give: args.on("give"),
            },
            "fold" => Turn::Fold {
                angle: args.number("angle")?.min(180),
            },
            "place" => Turn::Place(match args.some("at") {
                None => None,
                Some(at) => Some(spot(&at).ok_or_else(|| Error("Give it as 13.7563, 100.5018".into()))?),
            }),
            _ => return unknown().map(drop),
        };
        if [args.get("app"), args.get("url")].iter().any(|a| a.starts_with('-')) {
            return fail("That is not an app or an address");
        }
        self.turn_device(&one, turn)
    }
}

fn spot(at: &str) -> Option<(f64, f64)> {
    let (lat, lon) = at.split_once(',')?;
    let (lat, lon): (f64, f64) = (lat.trim().parse().ok()?, lon.trim().parse().ok()?);
    (lat.abs() <= 90. && lon.abs() <= 180.).then_some((lat, lon))
}

#[cfg(test)]
mod tests {
    use super::spot;

    #[test]
    fn a_place_on_earth_is_two_numbers() {
        assert_eq!(spot("13.75, 100.5"), Some((13.75, 100.5)));
        for bad in ["13", "91, 0", "0, 181", "a, b", "NaN, 0"] {
            assert_eq!(spot(bad), None, "{bad}");
        }
    }
}
