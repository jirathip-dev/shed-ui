use serde_json::{Value, json};
use shed_ui_core::glass::PARTS;
use shed_ui_core::{Glass, Touch, applet};
use shed_ui_forge::text;

use super::{address, run};
use crate::hub::Hub;
use crate::{Error, fail, now};

const WIDE: u32 = 1_280;
const HIGH: u32 = 800;

fn at(x: u32, y: u32) -> (u32, u32) {
    let on = |part: u32, size: u32| part.min(PARTS) * size / PARTS;
    (on(x, WIDE), on(y, HIGH))
}

fn key(name: &str, down: bool) -> Option<Value> {
    let (key, code) = match name {
        "enter" => ("Enter", 13),
        "backspace" => ("Backspace", 8),
        "delete" => ("Delete", 46),
        "tab" => ("Tab", 9),
        "escape" => ("Escape", 27),
        "up" => ("ArrowUp", 38),
        "down" => ("ArrowDown", 40),
        "left" => ("ArrowLeft", 37),
        "right" => ("ArrowRight", 39),
        _ => return None,
    };
    let text = if down && key == "Enter" { "\r" } else { "" };
    let kind = if down { "keyDown" } else { "keyUp" };
    Some(json!({"type": kind, "key": key, "code": key, "windowsVirtualKeyCode": code, "text": text}))
}

fn asks(how: &Touch) -> Option<Vec<(&'static str, Value)>> {
    const MOUSE: &str = "Input.dispatchMouseEvent";
    const KEY: &str = "Input.dispatchKeyEvent";
    Some(match how {
        Touch::Tap { x, y } => {
            let (x, y) = at(*x, *y);
            let mouse = |kind: &str| json!({"type": kind, "x": x, "y": y, "button": "left", "clickCount": 1});
            let still = json!({"type": "mouseMoved", "x": x, "y": y});
            vec![
                (MOUSE, still),
                (MOUSE, mouse("mousePressed")),
                (MOUSE, mouse("mouseReleased")),
            ]
        }
        Touch::Drag { x, y, to_x, to_y } => {
            let ((x, y), (to_x, to_y)) = (at(*x, *y), at(*to_x, *to_y));
            let by = |from: u32, to: u32| i64::from(from) - i64::from(to);
            let wheel = json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": by(x, to_x), "deltaY": by(y, to_y)});
            vec![(MOUSE, wheel)]
        }
        Touch::Write { text } => vec![("Input.insertText", json!({"text": text}))],
        Touch::Press { key: name } if name == "reload" => vec![("Page.reload", json!({}))],
        Touch::Press { key: name } => {
            vec![(KEY, key(name, true)?), (KEY, key(name, false)?)]
        }
    })
}

impl Hub {
    pub fn page_glass(&self, thread: &str) -> Option<Glass> {
        let (_, url) = self.chrome.open().into_iter().find(|(t, _)| t == thread)?;
        Some(Glass {
            id: format!("page/{thread}"),
            name: "Page of the agent".into(),
            about: url,
            buttons: vec!["back".into(), "reload".into()],
            place: None,
        })
    }

    pub fn page_picture(&self, thread: &str) -> Result<Vec<u8>, Error> {
        let (pipe, leaf) = self.leaf(thread, false)?;
        let ask = json!({"format": "jpeg", "quality": 75});
        let told = pipe.call(Some(&leaf.session), "Page.captureScreenshot", &ask)?;
        let bytes = applet::unfold(&text(&told, "/data")).filter(|b| !b.is_empty());
        bytes.ok_or_else(|| Error("The page gave no picture".into()))
    }

    pub fn touch_page(&self, thread: &str, how: &Touch) -> Result<(), Error> {
        let (pipe, leaf) = self.leaf(thread, false)?;
        if matches!(how, Touch::Press { key } if key == "back") {
            run(&pipe, &leaf, "history.back()").map_err(Error)?;
        } else {
            let Some(asks) = asks(how) else {
                return fail("The page has no such key");
            };
            for (method, params) in asks {
                pipe.call(Some(&leaf.session), method, &params)?;
            }
        }
        let url = address(&pipe, &leaf);
        self.chrome.used(thread, &url, now());
        Ok(())
    }

    /// Close an agent's page, and say so to every client.
    pub fn close_leaf(&self, thread: &str) {
        self.chrome.close(thread);
        self.renew_glass(thread);
    }

    /// Close the pages nobody used for a while, and forget those that are gone.
    pub fn mind_leaves(&self, now: u64) {
        for thread in self.chrome.old(now) {
            self.close_leaf(&thread);
        }
        let named: Vec<String> = {
            let world = self.world();
            let all = world.threads.iter().filter(|(_, l)| l.record.thread.glass.is_some());
            all.map(|(id, _)| id.clone()).collect()
        };
        for thread in named {
            self.has_leaf(&thread);
            self.renew_glass(&thread);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touch_lands_where_it_was_made() {
        let tap = asks(&Touch::Tap { x: 5_000, y: 2_500 }).unwrap();
        assert_eq!((&tap[1].1["x"], &tap[1].1["y"]), (&json!(640), &json!(200)));
        let drag = Touch::Drag {
            x: 5_000,
            y: 7_500,
            to_x: 5_000,
            to_y: 2_500,
        };
        assert_eq!(asks(&drag).unwrap()[0].1["deltaY"], 400);
        let enter = asks(&Touch::Press { key: "enter".into() }).unwrap();
        assert_eq!((&enter[0].1["text"], &enter[1].1["text"]), (&json!("\r"), &json!("")));
        assert!(asks(&Touch::Press { key: "power".into() }).is_none());
    }
}
