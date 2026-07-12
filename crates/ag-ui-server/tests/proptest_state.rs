//! Property-based test for state diff round-trip.
//!
//! **Property 11: State Diff Round-Trip**
//! **Validates: Requirements 12.2**

use ag_ui_server::diff_states;
use proptest::prelude::*;
use serde_json::Value;

/// Generate arbitrary JSON values suitable for state objects.
/// Use simple JSON objects with string/number/bool/null leaf values.
fn arb_json_object() -> impl Strategy<Value = Value> {
    proptest::collection::hash_map(
        "[a-z]{1,5}",
        prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::Bool),
            any::<i64>().prop_map(|n| Value::Number(n.into())),
            "[a-z ]{0,10}".prop_map(Value::String),
        ],
        0..6,
    )
    .prop_map(|m| Value::Object(m.into_iter().collect()))
}

proptest! {
    /// Property 11: State Diff Round-Trip
    ///
    /// For any two JSON values `old` and `new`, applying `diff_states(old, new)`
    /// as a JSON Patch to `old` SHALL produce `new`.
    ///
    /// **Validates: Requirements 12.2**
    #[test]
    fn state_diff_round_trip(
        old in arb_json_object(),
        new in arb_json_object(),
    ) {
        let patch_ops = diff_states(&old, &new);

        // Convert Vec<Value> back into a json_patch::Patch
        let patch_value = Value::Array(patch_ops);
        let patch: json_patch::Patch = serde_json::from_value(patch_value)
            .expect("diff_states output should be valid RFC 6902 patch");

        let mut patched = old.clone();
        json_patch::patch(&mut patched, &patch)
            .expect("applying the patch should succeed");

        prop_assert_eq!(&patched, &new);
    }
}
