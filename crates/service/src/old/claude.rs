use serde_json::Value;

use super::{Line, Said, spoken, when};

pub fn read(line: &Value) -> Line {
    let text = |key: &str| line.get(key).and_then(Value::as_str);
    let on = |key: &str| line.get(key).and_then(Value::as_bool) == Some(true);
    let mut read = Line {
        session: text("sessionId").map(Into::into),
        cwd: text("cwd").map(Into::into),
        named: text("customTitle").or_else(|| text("summary")).map(Into::into),
        side: on("isSidechain"),
        said: None,
    };
    let me = match text("type") {
        Some("user") => true,
        Some("assistant") => false,
        _ => return read,
    };
    if on("isMeta") || on("isCompactSummary") {
        return read;
    }
    let said = line.pointer("/message/content").and_then(|c| spoken(c, &["text"]));
    read.said = said.map(|text| Said {
        me,
        text,
        at: when(line),
    });
    read
}
