use serde_json::Value;

fn is(kind: &str, value: &Value) -> bool {
    match kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => true,
    }
}

fn typed(schema: &Value, value: &Value) -> bool {
    match schema.get("type") {
        Some(Value::String(kind)) => is(kind, value),
        Some(Value::Array(kinds)) => kinds.iter().filter_map(Value::as_str).any(|k| is(k, value)),
        _ => true,
    }
}

fn keys(schema: &Value, value: &serde_json::Map<String, Value>, at: &str) -> Option<String> {
    let needs = schema.get("required").and_then(Value::as_array).into_iter().flatten();
    let lacks = needs.filter_map(Value::as_str).find(|k| !value.contains_key(*k));
    if let Some(key) = lacks {
        return Some(format!("{at}.{key} is missing"));
    }
    value.iter().find_map(|(key, value)| {
        let at = format!("{at}.{key}");
        let own = schema.get("properties").and_then(|p| p.get(key));
        match own.or_else(|| schema.get("additionalProperties")) {
            Some(Value::Bool(false)) => Some(format!("{at} is not known")),
            Some(schema) => look(schema, value, &at),
            None => None,
        }
    })
}

fn look(schema: &Value, value: &Value, at: &str) -> Option<String> {
    if !typed(schema, value) {
        let kind = schema.get("type").map_or_default(ToString::to_string);
        return Some(format!("{at} must be {kind}"));
    }
    if let Some(all) = schema
        .get("enum")
        .and_then(Value::as_array)
        .filter(|all| !all.contains(value))
    {
        return Some(format!("{at} must be one of {}", Value::from(all.clone())));
    }
    match value {
        Value::Object(value) => keys(schema, value, at),
        Value::Array(all) => {
            let schema = schema.get("items")?;
            let mut all = all.iter().enumerate();
            all.find_map(|(n, value)| look(schema, value, &format!("{at}[{n}]")))
        }
        _ => None,
    }
}

/// Where a value does not fit a JSON schema. Knows types, properties, items and enums.
pub fn misfit(schema: &Value, value: &Value) -> Option<String> {
    look(schema, value, "value")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_value_is_held_against_its_schema() {
        let schema = json!({
            "type": "object", "required": ["name"], "additionalProperties": false,
            "properties": {
                "name": {"type": "string"},
                "count": {"type": ["integer", "null"]},
                "all": {"type": "array", "items": {"enum": ["a", "b"]}},
            },
        });
        let says = |value: Value| misfit(&schema, &value);
        assert_eq!(says(json!({"name": "x", "count": 2, "all": ["a"]})), None);
        assert_eq!(says(json!({"name": "x", "count": null})), None);
        assert_eq!(says(json!({})).unwrap(), "value.name is missing");
        assert_eq!(says(json!([])).unwrap(), "value must be \"object\"");
        assert_eq!(
            says(json!({"name": "x", "more": 1})).unwrap(),
            "value.more is not known"
        );
        assert!(says(json!({"name": "x", "count": 1.5})).is_some());
        assert_eq!(
            says(json!({"name": "x", "all": ["a", "c"]})).unwrap(),
            "value.all[1] must be one of [\"a\",\"b\"]"
        );
    }
}
