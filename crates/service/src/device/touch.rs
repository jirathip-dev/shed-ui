use serde_json::json;
use shed_ui_core::Touch;
use shed_ui_core::glass::PARTS;

use super::bench::word;
use super::list::Make;
use crate::{Error, fail};

const STEPS: u32 = 10;

/// The buttons a device has besides its picture.
pub const fn buttons(make: Make) -> &'static [&'static str] {
    match make {
        Make::Apple => &["home", "turn left", "turn right", "upright"],
        Make::Android => &["home", "back", "recents", "power", "turn left", "turn right", "upright"],
    }
}

/// Whether a button turns the picture.
pub fn turns(key: &str) -> bool {
    matches!(key, "turn left" | "turn right" | "upright")
}

fn share(part: u32) -> f64 {
    f64::from(part.min(PARTS)) / f64::from(PARTS)
}

fn plain(text: &str) -> bool {
    text.chars()
        .all(|c| c == '\n' || c == '\t' || c == ' ' || c.is_ascii_graphic())
}

fn apple(id: &str, how: &Touch) -> Result<String, Error> {
    let on = word(id);
    let agent = format!("--session shed-ui-hand --platform ios --udid {on}");
    Ok(match how {
        Touch::Tap { x, y } => format!("serve_sim tap {} {} -d {on}", share(*x), share(*y)),
        Touch::Drag { x, y, to_x, to_y } => {
            let between = |from: u32, to: u32, step: u32| {
                (share(from) * f64::from(STEPS - step) + share(to) * f64::from(step)) / f64::from(STEPS)
            };
            let at = |kind: &str, step: u32| json!({"type": kind, "x": between(*x, *to_x, step), "y": between(*y, *to_y, step)});
            let mut all = vec![at("begin", 0)];
            all.extend((1..=STEPS).map(|step| at("move", step)));
            all.push(at("end", STEPS));
            format!("serve_sim gesture {} -d {on}", word(&json!(all).to_string()))
        }
        Touch::Write { text } => {
            let slow = format!("agent_device type {} {agent}", word(text));
            if plain(text) {
                format!("serve_sim type {} -d {on} || {slow}", word(text))
            } else {
                slow
            }
        }
        Touch::Press { key } => match key.as_str() {
            "home" => format!("serve_sim button home -d {on}"),
            "turn left" => format!("serve_sim rotate landscape_left -d {on}"),
            "turn right" => format!("serve_sim rotate landscape_right -d {on}"),
            "upright" => format!("serve_sim rotate portrait -d {on}"),
            "enter" => format!(
                "serve_sim type {} -d {on} || agent_device keyboard enter {agent}",
                word("\n")
            ),
            "tab" => format!("serve_sim type {} -d {on}", word("\t")),
            "backspace" => format!("agent_device type {} {agent}", word("\u{8}")),
            _ => return fail("The simulator has no such key"),
        },
    })
}

fn android(id: &str, how: &Touch, (wide, high): (u32, u32)) -> Result<String, Error> {
    let shell = format!("adb -s {} shell", word(id));
    let on = |x: u32, y: u32| (x.min(PARTS) * wide / PARTS, y.min(PARTS) * high / PARTS);
    let key = |code: u32| Ok(format!("{shell} input keyevent {code}"));
    let turn = |to: u32| {
        Ok(format!(
            "{shell} settings put system accelerometer_rotation 0 && {shell} settings put system user_rotation {to}"
        ))
    };
    match how {
        Touch::Tap { x, y } => {
            let (x, y) = on(*x, *y);
            Ok(format!("{shell} input tap {x} {y}"))
        }
        Touch::Drag { x, y, to_x, to_y } => {
            let ((x, y), (to_x, to_y)) = (on(*x, *y), on(*to_x, *to_y));
            Ok(format!("{shell} input swipe {x} {y} {to_x} {to_y} 250"))
        }
        Touch::Write { text } if plain(text) => {
            let lines = text.split('\n').map(|line| match line {
                "" => "true".to_owned(),
                line => {
                    let line = line.replace([' ', '\t'], "%s");
                    format!("{shell} input text {}", word(&word(&line)))
                }
            });
            let lines: Vec<String> = lines.collect();
            Ok(lines.join(&format!(" && {shell} input keyevent 66 && ")))
        }
        Touch::Write { .. } => fail("Android takes only plain letters this way"),
        Touch::Press { key: name } => match name.as_str() {
            "home" => key(3),
            "back" => key(4),
            "recents" => key(187),
            "power" => key(26),
            "enter" => key(66),
            "backspace" => key(67),
            "delete" => key(112),
            "tab" => key(61),
            "escape" => key(111),
            "up" => key(19),
            "down" => key(20),
            "left" => key(21),
            "right" => key(22),
            "upright" => turn(0),
            "turn left" => turn(1),
            "turn right" => turn(3),
            _ => fail("The phone has no such key"),
        },
    }
}

/// The script that does to a device what a person did to its picture of this size.
pub fn script(make: Make, id: &str, how: &Touch, size: (u32, u32)) -> Result<String, Error> {
    match make {
        Make::Apple => apple(id, how),
        Make::Android => android(id, how, size),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touch_becomes_what_the_device_knows() {
        let tap = Touch::Tap { x: 5_000, y: 2_500 };
        let on = |make, how: &Touch| script(make, "D 1", how, (1_080, 2_400)).unwrap();
        assert_eq!(on(Make::Apple, &tap), "serve_sim tap 0.5 0.25 -d 'D 1'");
        assert_eq!(on(Make::Android, &tap), "adb -s 'D 1' shell input tap 540 600");
        let drag = Touch::Drag {
            x: 0,
            y: 10_000,
            to_x: 0,
            to_y: 5_000,
        };
        assert!(on(Make::Android, &drag).ends_with("swipe 0 2400 0 1200 250"));
        let drag = on(Make::Apple, &drag);
        assert_eq!(drag.matches("\"move\"").count(), 10);
        assert!(drag.contains("\"end\""), "{drag}");
    }

    #[test]
    fn letters_are_never_a_command() {
        let write = |text: &str| Touch::Write { text: text.into() };
        let said = script(Make::Android, "a", &write("it's\n\n$(x) y"), (1, 1)).unwrap();
        let line = |text: &str| format!("adb -s 'a' shell input text {}", word(&word(text)));
        let enter = "adb -s 'a' shell input keyevent 66";
        let all = [&line("it's"), enter, "true", enter, &line("$(x)%sy")];
        assert_eq!(said, all.join(" && "));
        assert!(script(Make::Android, "a", &write("é"), (1, 1)).is_err());
        let odd = script(Make::Apple, "a", &write("é"), (1, 1)).unwrap();
        assert!(odd.starts_with("agent_device type 'é'"));
        for make in [Make::Apple, Make::Android] {
            for key in buttons(make) {
                let how = Touch::Press { key: (*key).into() };
                assert!(script(make, "a", &how, (1, 1)).is_ok(), "{key}");
            }
        }
    }
}
