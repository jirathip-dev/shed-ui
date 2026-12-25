use serde_json::Value;

use super::{Line, Said, spoken, when};

pub fn read(line: &Value) -> Line {
    let mut read = Line::default();
    let Some(body) = line.get("payload") else { return read };
    let text = |key: &str| body.get(key).and_then(Value::as_str);
    match line.get("type").and_then(Value::as_str) {
        Some("session_meta") => {
            read.session = text("id").map(Into::into);
            read.cwd = text("cwd").map(Into::into);
            read.side = body.get("source").is_some_and(Value::is_object);
        }
        Some("response_item") if text("type") == Some("message") => {
            let me = match text("role") {
                Some("user") => true,
                Some("assistant") => false,
                _ => return read,
            };
            let said = body
                .get("content")
                .and_then(|c| spoken(c, &["input_text", "output_text"]));
            read.said = said.map(|text| Said {
                me,
                text,
                at: when(line),
            });
        }
        _ => {}
    }
    read
}
