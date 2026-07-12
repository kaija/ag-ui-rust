//! Property-based tests for RunAgentInput serialization round-trip.
//!
//! **Validates: Requirements 3.5, 3.1, 3.2**

use ag_ui_protocol::*;
use proptest::prelude::*;
use serde_json::Value;

// --- Shared strategies (duplicated from proptest_message.rs for independence) ---

fn arb_string() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_ ]{0,32}"
}

fn arb_id() -> impl Strategy<Value = String> {
    "[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}"
}

fn arb_json_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| Value::Number(n.into())),
        arb_string().prop_map(Value::String),
    ]
}

/// A JSON value suitable for `Option<Value>` metadata fields.
/// Excludes `Value::Null` since `Some(Null)` serializes as `null` which
/// serde deserializes back to `None` — not round-trippable.
fn arb_json_value_non_null() -> impl Strategy<Value = Value> {
    prop_oneof![
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| Value::Number(n.into())),
        arb_string().prop_map(Value::String),
    ]
}

fn arb_json_map() -> impl Strategy<Value = serde_json::Map<String, Value>> {
    proptest::collection::hash_map(arb_string(), arb_json_value(), 0..4)
        .prop_map(|m| m.into_iter().collect::<serde_json::Map<String, Value>>())
}

fn arb_optional_string() -> impl Strategy<Value = Option<String>> {
    proptest::option::of(arb_string())
}

// --- Message strategies (subset needed for RunAgentInput.messages) ---

fn arb_function_call() -> impl Strategy<Value = FunctionCall> {
    (arb_string(), arb_string()).prop_map(|(name, arguments)| FunctionCall { name, arguments })
}

fn arb_tool_call() -> impl Strategy<Value = ToolCall> {
    (arb_id(), arb_function_call(), arb_optional_string()).prop_map(
        |(id, function, encrypted_value)| ToolCall {
            id,
            call_type: ToolCallType::Function,
            function,
            encrypted_value,
        },
    )
}

fn arb_input_content_source() -> impl Strategy<Value = InputContentSource> {
    prop_oneof![
        (arb_string(), arb_string())
            .prop_map(|(value, mime_type)| InputContentSource::Data { value, mime_type }),
        (arb_string(), arb_optional_string())
            .prop_map(|(value, mime_type)| InputContentSource::Url { value, mime_type }),
    ]
}

fn arb_input_content() -> impl Strategy<Value = InputContent> {
    prop_oneof![
        arb_string().prop_map(|text| InputContent::Text { text }),
        (
            arb_input_content_source(),
            proptest::option::of(arb_json_value_non_null())
        )
            .prop_map(|(source, metadata)| InputContent::Image { source, metadata }),
        (
            arb_input_content_source(),
            proptest::option::of(arb_json_value_non_null())
        )
            .prop_map(|(source, metadata)| InputContent::Audio { source, metadata }),
        (
            arb_input_content_source(),
            proptest::option::of(arb_json_value_non_null())
        )
            .prop_map(|(source, metadata)| InputContent::Video { source, metadata }),
        (
            arb_input_content_source(),
            proptest::option::of(arb_json_value_non_null())
        )
            .prop_map(|(source, metadata)| InputContent::Document { source, metadata }),
        (
            arb_string(),
            arb_optional_string(),
            arb_optional_string(),
            arb_optional_string(),
            arb_optional_string(),
        )
            .prop_map(
                |(mime_type, id, url, data, filename)| InputContent::Binary {
                    mime_type,
                    id,
                    url,
                    data,
                    filename,
                }
            ),
    ]
}

fn arb_user_content() -> impl Strategy<Value = UserContent> {
    prop_oneof![
        arb_string().prop_map(UserContent::Text),
        proptest::collection::vec(arb_input_content(), 1..4).prop_map(UserContent::Parts),
    ]
}

fn arb_developer_message() -> impl Strategy<Value = DeveloperMessage> {
    (
        arb_id(),
        arb_string(),
        arb_optional_string(),
        arb_optional_string(),
    )
        .prop_map(|(id, content, name, encrypted_value)| DeveloperMessage {
            id,
            content,
            name,
            encrypted_value,
        })
}

fn arb_system_message() -> impl Strategy<Value = SystemMessage> {
    (
        arb_id(),
        arb_string(),
        arb_optional_string(),
        arb_optional_string(),
    )
        .prop_map(|(id, content, name, encrypted_value)| SystemMessage {
            id,
            content,
            name,
            encrypted_value,
        })
}

fn arb_assistant_message() -> impl Strategy<Value = AssistantMessage> {
    (
        arb_id(),
        arb_optional_string(),
        arb_optional_string(),
        proptest::option::of(proptest::collection::vec(arb_tool_call(), 1..3)),
        arb_optional_string(),
    )
        .prop_map(
            |(id, content, name, tool_calls, encrypted_value)| AssistantMessage {
                id,
                content,
                name,
                tool_calls,
                encrypted_value,
            },
        )
}

fn arb_user_message() -> impl Strategy<Value = UserMessage> {
    (
        arb_id(),
        arb_user_content(),
        arb_optional_string(),
        arb_optional_string(),
    )
        .prop_map(|(id, content, name, encrypted_value)| UserMessage {
            id,
            content,
            name,
            encrypted_value,
        })
}

fn arb_tool_message() -> impl Strategy<Value = ToolMessage> {
    (
        arb_id(),
        arb_string(),
        arb_id(),
        arb_optional_string(),
        arb_optional_string(),
    )
        .prop_map(
            |(id, content, tool_call_id, error, encrypted_value)| ToolMessage {
                id,
                content,
                tool_call_id,
                error,
                encrypted_value,
            },
        )
}

fn arb_activity_message() -> impl Strategy<Value = ActivityMessage> {
    (arb_id(), arb_string(), arb_json_map()).prop_map(|(id, activity_type, content)| {
        ActivityMessage {
            id,
            activity_type,
            content,
        }
    })
}

fn arb_reasoning_message() -> impl Strategy<Value = ReasoningMessage> {
    (arb_id(), arb_string(), arb_optional_string()).prop_map(|(id, content, encrypted_value)| {
        ReasoningMessage {
            id,
            content,
            encrypted_value,
        }
    })
}

fn arb_message() -> impl Strategy<Value = Message> {
    prop_oneof![
        arb_developer_message().prop_map(Message::Developer),
        arb_system_message().prop_map(Message::System),
        arb_assistant_message().prop_map(Message::Assistant),
        arb_user_message().prop_map(Message::User),
        arb_tool_message().prop_map(Message::Tool),
        arb_activity_message().prop_map(Message::Activity),
        arb_reasoning_message().prop_map(Message::Reasoning),
    ]
}

// --- RunAgentInput sub-type strategies ---

fn arb_context() -> impl Strategy<Value = Context> {
    (arb_string(), arb_string()).prop_map(|(description, value)| Context { description, value })
}

fn arb_tool() -> impl Strategy<Value = Tool> {
    (
        arb_string(),
        arb_string(),
        proptest::option::of(arb_json_value_non_null()),
    )
        .prop_map(|(name, description, parameters)| Tool {
            name,
            description,
            parameters,
            metadata: None,
        })
}

fn arb_resume_status() -> impl Strategy<Value = ResumeStatus> {
    prop_oneof![Just(ResumeStatus::Resolved), Just(ResumeStatus::Cancelled),]
}

fn arb_resume_entry() -> impl Strategy<Value = ResumeEntry> {
    (
        arb_id(),
        arb_resume_status(),
        proptest::option::of(arb_json_value_non_null()),
    )
        .prop_map(|(interrupt_id, status, payload)| ResumeEntry {
            interrupt_id,
            status,
            payload,
        })
}

fn arb_run_agent_input() -> impl Strategy<Value = RunAgentInput> {
    (
        arb_id(),                                                                  // thread_id
        arb_id(),                                                                  // run_id
        arb_optional_string(),                                                     // parent_run_id
        arb_json_value(),                                                          // state
        proptest::collection::vec(arb_message(), 0..3),                            // messages
        proptest::collection::vec(arb_tool(), 0..3),                               // tools
        proptest::collection::vec(arb_context(), 0..3),                            // context
        arb_json_value(), // forwarded_props
        proptest::option::of(proptest::collection::vec(arb_resume_entry(), 1..3)), // resume
    )
        .prop_map(
            |(
                thread_id,
                run_id,
                parent_run_id,
                state,
                messages,
                tools,
                context,
                forwarded_props,
                resume,
            )| {
                RunAgentInput {
                    thread_id,
                    run_id,
                    parent_run_id,
                    state,
                    messages,
                    tools,
                    context,
                    forwarded_props,
                    resume,
                }
            },
        )
}

// --- Property Test ---

proptest! {
    /// Property 3: Serialization Round-Trip for RunAgentInput
    ///
    /// For any valid RunAgentInput value, serializing to JSON and deserializing back
    /// produces an equal value.
    ///
    /// **Validates: Requirements 3.5, 3.1, 3.2**
    #[test]
    fn run_agent_input_round_trip(input in arb_run_agent_input()) {
        let json_value = serde_json::to_value(&input).expect("serialize to Value");
        let deserialized: RunAgentInput = serde_json::from_value(json_value).expect("deserialize from Value");
        prop_assert_eq!(&input, &deserialized);
    }
}
