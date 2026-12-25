use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value, json};
use shed_ui_forge::text;

use super::bench::{Bench, word};
use super::list::Make;
use crate::{Error, fail};

const LIMIT: Duration = Duration::from_secs(40);
const ON: &[(&str, &str)] = &[("on", "On"), ("off", "Off")];

/// Something about a device that has a few values.
pub struct Dial {
    pub key: &'static str,
    pub name: &'static str,
    pub values: &'static [(&'static str, &'static str)],
}

const fn dial(key: &'static str, name: &'static str, values: &'static [(&'static str, &'static str)]) -> Dial {
    Dial { key, name, values }
}

const LOOK: Dial = dial("appearance", "Appearance", &[("light", "Light"), ("dark", "Dark")]);

const APPLE: &[Dial] = &[
    LOOK,
    dial(
        "text-size",
        "Text size",
        &[
            ("small", "Small"),
            ("large", "Default"),
            ("extra-extra-large", "Large"),
            ("accessibility-large", "Extra large"),
        ],
    ),
    dial("increase-contrast", "Increase contrast", ON),
    dial("reduce-motion", "Reduce motion", ON),
    dial("reduce-transparency", "Reduce transparency", ON),
    dial("show-borders", "Button borders", ON),
    dial("voiceover", "VoiceOver", ON),
    dial(
        "liquid-glass",
        "Liquid Glass",
        &[("clear", "Clear"), ("tinted", "Tinted")],
    ),
    dial(
        "color-filter",
        "Colour filter",
        &[
            ("none", "None"),
            ("grayscale", "Greyscale"),
            ("red-green", "Red and green"),
            ("green-red", "Green and red"),
            ("blue-yellow", "Blue and yellow"),
        ],
    ),
];

const ANDROID: &[Dial] = &[
    LOOK,
    dial(
        "text-size",
        "Text size",
        &[
            ("0.85", "Small"),
            ("1.0", "Default"),
            ("1.15", "Large"),
            ("1.3", "Extra large"),
        ],
    ),
    dial("reduce-motion", "Reduce motion", ON),
    dial("network", "Network", ON),
];

pub const fn dials(make: Make) -> &'static [Dial] {
    match make {
        Make::Apple => APPLE,
        Make::Android => ANDROID,
    }
}

const SCALES: [&str; 3] = [
    "animator_duration_scale",
    "transition_animation_scale",
    "window_animation_scale",
];

/// What apps can be allowed, with Android's names for it.
pub const RIGHTS: [(&str, &str, &[&str]); 9] = [
    ("camera", "Camera", &["CAMERA"]),
    ("microphone", "Microphone", &["RECORD_AUDIO"]),
    ("photos", "Photos", &["READ_MEDIA_IMAGES", "READ_EXTERNAL_STORAGE"]),
    (
        "location",
        "Location",
        &["ACCESS_FINE_LOCATION", "ACCESS_COARSE_LOCATION"],
    ),
    ("contacts", "Contacts", &["READ_CONTACTS", "WRITE_CONTACTS"]),
    ("calendar", "Calendar", &["READ_CALENDAR", "WRITE_CALENDAR"]),
    ("notifications", "Notifications", &["POST_NOTIFICATIONS"]),
    ("motion", "Motion", &["ACTIVITY_RECOGNITION"]),
    ("reminders", "Reminders", &[]),
];

/// How a device is set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Looks {
    pub now: BTreeMap<String, String>,
    /// The apps that were installed on it, with their ids first.
    pub apps: Vec<(String, String)>,
    pub front: String,
}

fn looks(make: Make, id: &str) -> String {
    let on = word(id);
    match make {
        Make::Apple => format!(
            r#"
ui() {{ xcrun simctl ui {on} "$1" 2>/dev/null; }}
echo "@@ ui"
serve_sim ui status --json -d {on} 2>/dev/null ||
  printf '{{"appearance":"%s","text-size":"%s","increase-contrast":"%s"}}\n' "$(ui appearance)" "$(ui content_size)" "$(ui increase_contrast)"
echo "@@ apps"
xcrun simctl listapps {on} | plutil -convert json -o - - 2>/dev/null
exit 0"#
        ),
        Make::Android => format!(
            r#"
at() {{ adb -s {on} shell "$@" 2>/dev/null; }}
echo "@@ night"; at cmd uimode night
echo "@@ scale"; at settings get system font_scale
echo "@@ still"; at settings get global animator_duration_scale
echo "@@ wifi"; at settings get global wifi_on
echo "@@ front"; at dumpsys window | grep -m 1 -E 'mCurrentFocus|mFocusedApp'
echo "@@ packages"; at pm list packages -3
exit 0"#
        ),
    }
}

fn switched(on: bool) -> String {
    (if on { "on" } else { "off" }).to_owned()
}

fn nearest(scale: &str) -> Option<String> {
    let scale: f64 = scale.parse().ok()?;
    let far = |v: &str| v.parse::<f64>().map_or(9., |v| (v - scale).abs());
    let known = ANDROID.get(1)?.values.iter();
    known
        .min_by(|a, b| far(a.0).total_cmp(&far(b.0)))
        .map(|v| v.0.to_owned())
}

impl Looks {
    fn read(said: &str) -> Self {
        let mut looks = Self::default();
        for part in said.split("@@ ").skip(1) {
            let (head, rest) = part.split_once('\n').unwrap_or((part, ""));
            let rest = rest.trim();
            let mut set = |key: &str, value: Option<String>| {
                looks.now.extend(value.map(|v| (key.to_owned(), v)));
            };
            match head {
                "ui" => {
                    let all: BTreeMap<String, String> = serde_json::from_str(rest).unwrap_or_default();
                    for (key, value) in all {
                        let value = match value.trim() {
                            "enabled" => "on",
                            "disabled" => "off",
                            other => other,
                        };
                        set(&key, Some(value.to_owned()));
                    }
                }
                "apps" => {
                    let all: Value = serde_json::from_str(rest).unwrap_or_default();
                    for (id, app) in all.as_object().into_iter().flatten() {
                        if text(app, "/ApplicationType") == "User" {
                            looks.apps.push((id.clone(), text(app, "/CFBundleDisplayName")));
                        }
                    }
                }
                "night" if rest.contains("yes") => set("appearance", Some("dark".into())),
                "night" if rest.contains("no") => set("appearance", Some("light".into())),
                "scale" => set("text-size", nearest(rest).or_else(|| Some("1.0".into()))),
                "still" => set("reduce-motion", Some(switched(rest.parse() == Ok(0.)))),
                "wifi" => set("network", Some(switched(rest == "1"))),
                "front" => {
                    let app = rest.split_whitespace().find_map(|w| w.split_once('/'));
                    app.map_or("", |(app, _)| app).clone_into(&mut looks.front);
                }
                "packages" => {
                    let all = rest.lines().filter_map(|l| l.trim().strip_prefix("package:"));
                    looks.apps.extend(all.map(|a| (a.to_owned(), String::new())));
                }
                _ => {}
            }
        }
        for (id, name) in &mut looks.apps {
            if name.is_empty() {
                id.clone_into(name);
            }
        }
        looks.apps.sort_by_key(|(_, name)| name.to_lowercase());
        looks
    }

    pub fn of(bench: &Bench, make: Make, id: &str) -> Result<Self, Error> {
        Ok(Self::read(&bench.text(&looks(make, id), LIMIT)?))
    }
}

/// Something a person changes on a device.
#[derive(Debug, Clone, Copy)]
pub enum Turn<'a> {
    Dial { key: &'a str, value: &'a str },
    Place(Option<(f64, f64)>),
    Right { app: &'a str, right: &'a str, give: bool },
    Visit { url: &'a str },
    Start { app: &'a str },
    Stop { app: &'a str },
    Push { app: &'a str, text: &'a str },
    Fold { angle: u64 },
    Off,
}

fn apple(id: &str, turn: Turn<'_>) -> String {
    let on = word(id);
    match turn {
        Turn::Dial { key, value } => {
            let value = word(value);
            match key {
                "appearance" => format!("xcrun simctl ui {on} appearance {value}"),
                "text-size" => format!("xcrun simctl ui {on} content_size {value}"),
                key => format!("serve_sim ui {} {value} -d {on}", word(key)),
            }
        }
        Turn::Place(None) => format!("xcrun simctl location {on} clear"),
        Turn::Place(Some((lat, lon))) => format!("xcrun simctl location {on} set {lat},{lon}"),
        Turn::Right { app, right, give } => {
            let (app, right) = (word(app), word(right));
            let verb = if give { "grant" } else { "revoke" };
            if right == "'notifications'" {
                format!("serve_sim permissions {verb} {right} {app} -d {on}")
            } else {
                format!("xcrun simctl privacy {on} {verb} {right} {app}")
            }
        }
        Turn::Visit { url } => format!("xcrun simctl openurl {on} {}", word(url)),
        Turn::Start { app } => format!("xcrun simctl launch {on} {}", word(app)),
        Turn::Stop { app } => format!("xcrun simctl terminate {on} {}", word(app)),
        Turn::Push { app, text } => {
            let sent = json!({"aps": {"alert": text}}).to_string();
            format!("printf %s {} | xcrun simctl push {on} {} -", word(&sent), word(app))
        }
        Turn::Fold { angle } => format!("serve_sim fold {angle} -d {on}"),
        Turn::Off => format!("serve_sim --kill {on} >/dev/null 2>&1; xcrun simctl shutdown {on}"),
    }
}

fn android(id: &str, turn: Turn<'_>) -> Result<String, Error> {
    let adb = format!("adb -s {}", word(id));
    let far = |text: &str| word(&word(text));
    let virtual_one = id.starts_with("emulator-");
    Ok(match turn {
        Turn::Dial { key, value } => match (key, value) {
            ("appearance", look) => format!(
                "{adb} shell cmd uimode night {}",
                if look == "dark" { "yes" } else { "no" }
            ),
            ("text-size", size) => format!("{adb} shell settings put system font_scale {}", far(size)),
            ("reduce-motion", still) => {
                let scale = u8::from(still != "on");
                let all = SCALES.map(|s| format!("{adb} shell settings put global {s} {scale}"));
                all.join(" && ")
            }
            ("network", on) => {
                let verb = if on == "on" { "enable" } else { "disable" };
                format!("{adb} shell svc wifi {verb} && {adb} shell svc data {verb}")
            }
            _ => return fail("Android has no such setting"),
        },
        Turn::Place(Some((lat, lon))) if virtual_one => format!("{adb} emu geo fix {lon} {lat}"),
        Turn::Place(_) => return fail("Only the place of an emulator can be set"),
        Turn::Right { app, right, give } => {
            let known = RIGHTS.iter().find(|r| r.0 == right).map_or(&[][..], |r| r.2);
            if known.is_empty() {
                return fail("Android has no such permission");
            }
            let verb = if give { "grant" } else { "revoke" };
            let one = |right: &&str| format!("{adb} shell pm {verb} {} android.permission.{right} && ok=1", far(app));
            let all: Vec<String> = known.iter().map(one).collect();
            format!("{}\n[ -n \"$ok\" ]", all.join("\n"))
        }
        Turn::Visit { url } => format!("{adb} shell am start -a android.intent.action.VIEW -d {}", far(url)),
        Turn::Start { app } => format!(
            "{adb} shell monkey -p {} -c android.intent.category.LAUNCHER 1",
            far(app)
        ),
        Turn::Stop { app } => format!("{adb} shell am force-stop {}", far(app)),
        Turn::Off if virtual_one => format!("{adb} emu kill"),
        Turn::Off => return fail("Turn the phone off by hand"),
        Turn::Push { .. } | Turn::Fold { .. } => return fail("Only a simulator can do that"),
    })
}

/// Change something on a device.
pub fn change(bench: &Bench, make: Make, id: &str, turn: Turn<'_>) -> Result<(), Error> {
    if let Turn::Dial { key, value } = turn
        && !dials(make)
            .iter()
            .any(|d| d.key == key && d.values.iter().any(|v| v.0 == value))
    {
        return fail("The device has no such setting");
    }
    let script = match make {
        Make::Apple => apple(id, turn),
        Make::Android => android(id, turn)?,
    };
    bench.run(&script, LIMIT).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_read_from_both_makes() {
        let apple = Looks::read(
            "@@ ui\n{\"appearance\":\"dark\",\"increase-contrast\":\"disabled\",\"voiceover\":\"on\"}\n@@ apps\n\
             {\"b.app\":{\"ApplicationType\":\"User\",\"CFBundleDisplayName\":\"Shop\"},\"com.apple.x\":{\"ApplicationType\":\"System\"}}",
        );
        let now = |l: &Looks, key: &str| l.now.get(key).cloned().unwrap_or_default();
        assert_eq!(
            ["appearance", "increase-contrast", "voiceover"].map(|k| now(&apple, k)),
            ["dark", "off", "on"]
        );
        assert_eq!(apple.apps, [("b.app".to_owned(), "Shop".to_owned())]);
        let android = Looks::read(
            "@@ night\nNight mode: no\n@@ scale\n1.12\n@@ still\n0.0\n@@ wifi\n1\n@@ front\n  mCurrentFocus=Window{1a \
             u0 com.shop/com.shop.Main}\n@@ packages\npackage:com.shop\n",
        );
        assert_eq!(
            ["appearance", "text-size", "reduce-motion", "network"].map(|k| now(&android, k)),
            ["light", "1.15", "on", "on"]
        );
        assert_eq!((&*android.front, android.apps.len()), ("com.shop", 1));
    }

    #[test]
    fn what_a_person_writes_stays_one_word() {
        let bad = "x; rm -rf ~";
        let apple = apple("U", Turn::Visit { url: bad });
        assert_eq!(apple, "xcrun simctl openurl 'U' 'x; rm -rf ~'");
        let there = android("emulator-1", Turn::Start { app: bad }).unwrap();
        assert!(there.contains(r"-p ''\''x; rm -rf ~'\''' -c"), "{there}");
        assert!(android("R5", Turn::Off).is_err() && android("emulator-1", Turn::Off).is_ok());
    }
}
