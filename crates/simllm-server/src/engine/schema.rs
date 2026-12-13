//! Build a JSON value that satisfies a JSON Schema, deterministically. Used for
//! tool-call arguments and structured output (`response_format`, `responseSchema`).

use serde_json::{json, Map, Value};

pub fn sample(schema: &Value) -> Value {
    sample_depth(schema, schema, 0, "value")
}

fn resolve<'a>(root: &'a Value, schema: &'a Value) -> &'a Value {
    if let Some(r) = schema.get("$ref").and_then(Value::as_str) {
        let path = r.trim_start_matches("#/");
        let mut cur = root;
        for part in path.split('/') {
            match cur.get(part) {
                Some(v) => cur = v,
                None => return schema,
            }
        }
        return cur;
    }
    schema
}

fn sample_depth(root: &Value, schema: &Value, depth: usize, name: &str) -> Value {
    let schema = resolve(root, schema);
    if depth > 8 {
        return Value::Null;
    }
    if let Some(c) = schema.get("const") {
        return c.clone();
    }
    if let Some(e) = schema.get("enum").and_then(Value::as_array) {
        if let Some(first) = e.first() {
            return first.clone();
        }
    }
    if let Some(d) = schema.get("default") {
        return d.clone();
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        if let Some(first) = schema.get(key).and_then(Value::as_array).and_then(|a| {
            a.iter()
                .find(|s| s.get("type").and_then(Value::as_str) != Some("null"))
                .or(a.first())
        }) {
            return sample_depth(root, first, depth + 1, name);
        }
    }
    let ty = match schema.get("type") {
        Some(Value::String(s)) => s.to_lowercase(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .find(|t| *t != "null")
            .unwrap_or("null")
            .to_lowercase(),
        _ if schema.get("properties").is_some() => "object".into(),
        _ if schema.get("items").is_some() => "array".into(),
        _ => "string".into(),
    };
    match ty.as_str() {
        "object" => {
            let mut out = Map::new();
            if let Some(props) = schema.get("properties").and_then(Value::as_object) {
                let required: Vec<&str> = schema
                    .get("required")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                for (k, v) in props {
                    // Fill required properties, and optional ones too when the
                    // schema is small: a realistic model fills most fields.
                    if required.is_empty() || required.contains(&k.as_str()) || props.len() <= 4 {
                        out.insert(k.clone(), sample_depth(root, v, depth + 1, k));
                    }
                }
            }
            Value::Object(out)
        }
        "array" => {
            let item = schema.get("items").cloned().unwrap_or(json!({}));
            let n = schema
                .get("minItems")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .max(1);
            Value::Array(
                (0..n)
                    .map(|_| sample_depth(root, &item, depth + 1, name))
                    .collect(),
            )
        }
        "integer" => {
            let min = schema.get("minimum").and_then(Value::as_i64).unwrap_or(1);
            let max = schema
                .get("maximum")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MAX);
            json!(min.max(1).min(max))
        }
        "number" => {
            let min = schema.get("minimum").and_then(Value::as_f64).unwrap_or(1.5);
            let max = schema
                .get("maximum")
                .and_then(Value::as_f64)
                .unwrap_or(f64::MAX);
            json!(min.max(1.5).min(max))
        }
        "boolean" => json!(true),
        "null" => Value::Null,
        _ => {
            let s = match schema.get("format").and_then(Value::as_str) {
                Some("date") => "2025-01-01".to_string(),
                Some("date-time") => "2025-01-01T00:00:00Z".to_string(),
                Some("email") => "user@example.com".to_string(),
                Some("uri") | Some("url") => "https://example.com".to_string(),
                Some("uuid") => "00000000-0000-4000-8000-000000000000".to_string(),
                _ => format!("example {}", name.replace('_', " ")),
            };
            let min = schema.get("minLength").and_then(Value::as_u64).unwrap_or(0) as usize;
            let max = schema
                .get("maxLength")
                .and_then(Value::as_u64)
                .unwrap_or(u64::MAX) as usize;
            let mut s = s;
            while s.len() < min {
                s.push('x');
            }
            s.truncate(max.max(1));
            json!(s)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_required_fields_by_type() {
        let s = json!({
            "type": "object",
            "properties": {
                "location": {"type": "string"},
                "unit": {"type": "string", "enum": ["celsius", "fahrenheit"]},
                "days": {"type": "integer", "minimum": 3},
                "tags": {"type": "array", "items": {"type": "string"}},
                "nested": {"$ref": "#/$defs/n"}
            },
            "required": ["location", "unit", "days", "tags", "nested"],
            "$defs": {"n": {"type": "object", "properties": {"ok": {"type": "boolean"}}}}
        });
        assert_eq!(
            sample(&s),
            json!({"location": "example location", "unit": "celsius", "days": 3,
                   "tags": ["example tags"], "nested": {"ok": true}})
        );
    }
}
