//! One log line for each settings change: who changed what.
//!
//! Only numbers, switches and choices from a fixed list are written out with their
//! values. Free text (addresses, names, profile text, anything that could hold a
//! password or token) is named but never shown.

use serde::Serialize;
use serde_json::Value;

/// Log that `who` changed `area` from `before` to `after`, if anything changed.
pub fn settings_changed(who: &str, area: &str, before: &impl Serialize, after: &impl Serialize) {
    let (Ok(before), Ok(after)) = (serde_json::to_value(before), serde_json::to_value(after)) else { return };
    let changes = describe(&before, &after);
    if !changes.is_empty() {
        tracing::info!(by = %who, area, changed = %changes.join(", "), "settings changed");
    }
}

/// What changed between two settings, field by field (nested fields as `a.b`).
fn describe(before: &Value, after: &Value) -> Vec<String> {
    let mut out = Vec::new();
    walk("", before, after, &mut out);
    out
}

fn walk(path: &str, before: &Value, after: &Value, out: &mut Vec<String>) {
    if before == after {
        return;
    }
    if let (Value::Object(a), Value::Object(b)) = (before, after) {
        let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            let path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
            walk(&path, a.get(key).unwrap_or(&Value::Null), b.get(key).unwrap_or(&Value::Null), out);
        }
        return;
    }
    let shown = |v: &Value| match v {
        Value::Bool(_) | Value::Number(_) | Value::Null => Some(v.to_string()),
        // Enum choices are short kebab-case words; anything else could be private.
        Value::String(s) if is_choice(s) => Some(s.clone()),
        _ => None,
    };
    match (shown(before), shown(after)) {
        (Some(a), Some(b)) if !is_private(path) => out.push(format!("{path}: {a} -> {b}")),
        _ => out.push(path.to_owned()),
    }
}

fn is_choice(s: &str) -> bool {
    !s.is_empty() && s.len() <= 16 && s.chars().all(|c| c.is_ascii_lowercase() || c == '-')
}

/// Fields whose values never go in a log, whatever they look like.
fn is_private(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    ["password", "token", "secret", "key", "cookie", "url", "webhook", "description", "banned", "name"]
        .iter()
        .any(|word| path.contains(word))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn names_what_changed_and_shows_only_safe_values() {
        let before = json!({ "slots": 3, "enabled": false, "description": "hi", "quality": "lossless",
            "ntfy": { "url": "https://ntfy.sh/secret-topic", "token": "abc" }, "same": 1 });
        let after = json!({ "slots": 5, "enabled": true, "description": "hello", "quality": "hi-res",
            "ntfy": { "url": "https://ntfy.sh/other", "token": "xyz" }, "same": 1 });
        let changes = describe(&before, &after);
        assert_eq!(
            changes,
            [
                "description",
                "enabled: false -> true",
                "ntfy.token",
                "ntfy.url",
                "quality: \"lossless\" -> \"hi-res\"",
                "slots: 3 -> 5"
            ]
            .map(|s| s.replace('"', ""))
        );
        let all = changes.join(" ");
        let leaked = ["secret-topic", "other", "abc", "xyz", "hello"].iter().filter(|s| all.contains(*s)).count();
        assert_eq!(leaked, 0, "free text values stay out of the log line");
    }

    #[test]
    fn nothing_changed_says_nothing() {
        assert!(describe(&json!({ "a": 1 }), &json!({ "a": 1 })).is_empty());
    }
}
