//! JSON Patch (RFC 6902) helpers for `STATE_DELTA` events.

use serde_json::Value;

/// Compute the RFC 6902 patch that transforms `old` into `new`,
/// as the op list a `StateDeltaEvent.delta` expects.
pub fn diff_states(old: &Value, new: &Value) -> Vec<Value> {
    match serde_json::to_value(json_patch::diff(old, new)) {
        Ok(Value::Array(ops)) => ops,
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn diff_produces_rfc6902_ops() {
        let ops = diff_states(&json!({ "a": 1, "b": "x" }), &json!({ "a": 2, "b": "x" }));
        assert_eq!(
            ops,
            vec![json!({ "op": "replace", "path": "/a", "value": 2 })]
        );
    }

    #[test]
    fn identical_states_diff_to_empty() {
        assert!(diff_states(&json!({ "a": 1 }), &json!({ "a": 1 })).is_empty());
    }

    #[test]
    fn diff_add_field() {
        let ops = diff_states(&json!({}), &json!({ "x": 42 }));
        assert_eq!(ops, vec![json!({ "op": "add", "path": "/x", "value": 42 })]);
    }

    #[test]
    fn diff_remove_field() {
        let ops = diff_states(&json!({ "x": 42 }), &json!({}));
        assert_eq!(ops, vec![json!({ "op": "remove", "path": "/x" })]);
    }
}
