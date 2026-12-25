use serde_json::Value;
use shed_client::proto::Tokens;

use crate::old::when;

/// What one answer of a model used.
#[derive(Debug, PartialEq, Eq)]
pub struct Use {
    pub id: String,
    pub at: u64,
    pub model: String,
    pub tokens: Tokens,
}

/// An agent that writes down what each answer used.
pub struct Source {
    pub agent: &'static str,
    pub folder: &'static str,
    /// What every line of interest holds.
    pub mark: &'static [u8],
    pub read: fn(&Value) -> Option<Use>,
}

pub const SOURCES: [Source; 2] = [
    Source {
        agent: "claude-acp",
        folder: ".claude/projects",
        mark: b"\"cache_read_input_tokens\"",
        read: claude,
    },
    Source {
        agent: "codex-acp",
        folder: ".codex/sessions",
        mark: b"\"token_usage_record\"",
        read: codex,
    },
];

fn count(usage: &Value, key: &str) -> u64 {
    usage.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn word(of: &Value, key: &str) -> Option<String> {
    of.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn claude(line: &Value) -> Option<Use> {
    let message = line.get("message")?;
    let usage = message.get("usage")?;
    Some(Use {
        id: word(message, "id")?,
        at: when(line),
        model: word(message, "model").filter(|m| !m.starts_with('<'))?,
        tokens: Tokens {
            input: count(usage, "input_tokens"),
            cache_read: count(usage, "cache_read_input_tokens"),
            cache_write: count(usage, "cache_creation_input_tokens"),
            output: count(usage, "output_tokens"),
        },
    })
}

fn codex(line: &Value) -> Option<Use> {
    line.get("type").filter(|t| *t == "token_usage_record")?;
    let record = line.get("payload")?;
    let usage = record.get("usage")?;
    let (cache_read, cache_write) = (
        count(usage, "cached_input_tokens"),
        count(usage, "cache_write_input_tokens"),
    );
    Some(Use {
        id: word(record, "response_id")?,
        at: when(line),
        model: word(record, "model")?,
        tokens: Tokens {
            input: count(usage, "input_tokens").saturating_sub(cache_read.saturating_add(cache_write)),
            cache_read,
            cache_write,
            output: count(usage, "output_tokens"),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn claude_counts_each_answer_and_skips_what_no_model_said() {
        let line = |model: &str| {
            json!({"type": "assistant", "timestamp": "2026-01-02T03:04:05Z", "message": {"id": "m1", "model": model,
                "usage": {"input_tokens": 3, "cache_read_input_tokens": 100, "cache_creation_input_tokens": 20,
                    "output_tokens": 7}}})
        };
        let used = claude(&line("claude-a")).unwrap();
        assert_eq!((used.id.as_str(), used.at), ("m1", 1_767_323_045));
        let tokens = used.tokens;
        assert_eq!(
            [tokens.input, tokens.cache_read, tokens.cache_write, tokens.output],
            [3, 100, 20, 7]
        );
        assert_eq!(claude(&line("<synthetic>")), None);
    }

    #[test]
    fn codex_counts_cached_input_once() {
        let line = |kind: &str| {
            json!({"type": kind, "timestamp": "2026-01-02T03:04:05Z", "payload": {"response_id": "r1",
                "model": "gpt-a", "usage": {"input_tokens": 100, "cached_input_tokens": 60,
                    "cache_write_input_tokens": 10, "output_tokens": 5, "reasoning_output_tokens": 2}}})
        };
        let tokens = codex(&line("token_usage_record")).unwrap().tokens;
        assert_eq!(
            [tokens.input, tokens.cache_read, tokens.cache_write, tokens.output],
            [30, 60, 10, 5]
        );
        assert_eq!(codex(&line("compacted")), None);
    }
}
