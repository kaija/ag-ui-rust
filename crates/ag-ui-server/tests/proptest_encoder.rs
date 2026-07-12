//! Property-based tests for SSE frame round-trip via EventEncoder.
//!
//! **Property 10: SSE Frame Format Round-Trip**
//! **Validates: Requirements 6.1, 6.3, 6.4**
//!
//! For any Event, the EventEncoder output SHALL match the pattern
//! `data: {valid_json}\n\n` where the JSON portion is compact (no newlines
//! or indentation) and deserializes back to an equal Event value.

use ag_ui_protocol::*;
use ag_ui_server::EventEncoder;
use proptest::prelude::*;
use serde_json::Value;

// --- Shared strategies (duplicated from protocol crate proptest_events.rs for independence) ---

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

/// A JSON value suitable for `Option<Value>` fields.
/// Excludes `Value::Null` since `Some(Null)` serializes as `null` which
/// serde deserializes back to `None` — not round-trippable.
fn arb_json_value_non_null() -> impl Strategy<Value = Value> {
    prop_oneof![
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| Value::Number(n.into())),
        arb_string().prop_map(Value::String),
    ]
}

fn arb_optional_string() -> impl Strategy<Value = Option<String>> {
    proptest::option::of(arb_string())
}

fn arb_json_map() -> impl Strategy<Value = serde_json::Map<String, Value>> {
    proptest::collection::hash_map(arb_string(), arb_json_value(), 0..4)
        .prop_map(|m| m.into_iter().collect::<serde_json::Map<String, Value>>())
}

// --- Message strategies (subset needed for MessagesSnapshotEvent) ---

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

// --- Event sub-type strategies ---

fn arb_base_event() -> impl Strategy<Value = BaseEvent> {
    (
        proptest::option::of(any::<i64>()),
        proptest::option::of(arb_json_value_non_null()),
    )
        .prop_map(|(timestamp, raw_event)| BaseEvent {
            timestamp,
            raw_event,
        })
}

fn arb_interrupt() -> impl Strategy<Value = Interrupt> {
    (
        arb_id(),
        arb_string(),
        arb_optional_string(),
        arb_optional_string(),
        proptest::option::of(arb_json_value_non_null()),
        arb_optional_string(),
        proptest::option::of(arb_json_map()),
    )
        .prop_map(
            |(id, reason, message, tool_call_id, response_schema, expires_at, metadata)| {
                Interrupt {
                    id,
                    reason,
                    message,
                    tool_call_id,
                    response_schema,
                    expires_at,
                    metadata,
                }
            },
        )
}

fn arb_run_finished_outcome() -> impl Strategy<Value = RunFinishedOutcome> {
    prop_oneof![
        Just(RunFinishedOutcome::Success),
        proptest::collection::vec(arb_interrupt(), 1..3)
            .prop_map(|interrupts| RunFinishedOutcome::Interrupt { interrupts }),
    ]
}

fn arb_text_message_role() -> impl Strategy<Value = TextMessageRole> {
    Just(TextMessageRole::Assistant)
}

fn arb_reasoning_role() -> impl Strategy<Value = ReasoningRole> {
    Just(ReasoningRole::Reasoning)
}

fn arb_tool_result_role() -> impl Strategy<Value = ToolResultRole> {
    Just(ToolResultRole::Tool)
}

fn arb_reasoning_encrypted_value_subtype() -> impl Strategy<Value = ReasoningEncryptedValueSubtype>
{
    prop_oneof![
        Just(ReasoningEncryptedValueSubtype::ToolCall),
        Just(ReasoningEncryptedValueSubtype::Message),
    ]
}

// --- Event struct strategies ---

fn arb_run_started_event() -> impl Strategy<Value = RunStartedEvent> {
    (arb_base_event(), arb_id(), arb_id(), arb_optional_string()).prop_map(
        |(base, thread_id, run_id, parent_run_id)| RunStartedEvent {
            base,
            thread_id,
            run_id,
            parent_run_id,
            input: None,
        },
    )
}

fn arb_run_finished_event() -> impl Strategy<Value = RunFinishedEvent> {
    (
        arb_base_event(),
        arb_id(),
        arb_id(),
        proptest::option::of(arb_json_value_non_null()),
        proptest::option::of(arb_run_finished_outcome()),
    )
        .prop_map(
            |(base, thread_id, run_id, result, outcome)| RunFinishedEvent {
                base,
                thread_id,
                run_id,
                result,
                outcome,
            },
        )
}

fn arb_run_error_event() -> impl Strategy<Value = RunErrorEvent> {
    (arb_base_event(), arb_string(), arb_optional_string()).prop_map(|(base, message, code)| {
        RunErrorEvent {
            base,
            message,
            code,
        }
    })
}

fn arb_step_started_event() -> impl Strategy<Value = StepStartedEvent> {
    (arb_base_event(), arb_string())
        .prop_map(|(base, step_name)| StepStartedEvent { base, step_name })
}

fn arb_step_finished_event() -> impl Strategy<Value = StepFinishedEvent> {
    (arb_base_event(), arb_string())
        .prop_map(|(base, step_name)| StepFinishedEvent { base, step_name })
}

fn arb_text_message_start_event() -> impl Strategy<Value = TextMessageStartEvent> {
    (
        arb_base_event(),
        arb_id(),
        arb_text_message_role(),
        arb_optional_string(),
    )
        .prop_map(|(base, message_id, role, name)| TextMessageStartEvent {
            base,
            message_id,
            role,
            name,
        })
}

fn arb_text_message_content_event() -> impl Strategy<Value = TextMessageContentEvent> {
    (arb_base_event(), arb_id(), arb_string()).prop_map(|(base, message_id, delta)| {
        TextMessageContentEvent {
            base,
            message_id,
            delta,
        }
    })
}

fn arb_text_message_end_event() -> impl Strategy<Value = TextMessageEndEvent> {
    (arb_base_event(), arb_id())
        .prop_map(|(base, message_id)| TextMessageEndEvent { base, message_id })
}

fn arb_text_message_chunk_event() -> impl Strategy<Value = TextMessageChunkEvent> {
    (
        arb_base_event(),
        arb_optional_string(),
        proptest::option::of(arb_text_message_role()),
        arb_optional_string(),
        arb_optional_string(),
    )
        .prop_map(
            |(base, message_id, role, delta, name)| TextMessageChunkEvent {
                base,
                message_id,
                role,
                delta,
                name,
            },
        )
}

fn arb_thinking_start_event() -> impl Strategy<Value = ThinkingStartEvent> {
    (arb_base_event(), arb_optional_string())
        .prop_map(|(base, title)| ThinkingStartEvent { base, title })
}

fn arb_thinking_end_event() -> impl Strategy<Value = ThinkingEndEvent> {
    arb_base_event().prop_map(|base| ThinkingEndEvent { base })
}

fn arb_thinking_text_message_start_event() -> impl Strategy<Value = ThinkingTextMessageStartEvent> {
    arb_base_event().prop_map(|base| ThinkingTextMessageStartEvent { base })
}

fn arb_thinking_text_message_content_event()
-> impl Strategy<Value = ThinkingTextMessageContentEvent> {
    (arb_base_event(), arb_string())
        .prop_map(|(base, delta)| ThinkingTextMessageContentEvent { base, delta })
}

fn arb_thinking_text_message_end_event() -> impl Strategy<Value = ThinkingTextMessageEndEvent> {
    arb_base_event().prop_map(|base| ThinkingTextMessageEndEvent { base })
}

fn arb_tool_call_start_event() -> impl Strategy<Value = ToolCallStartEvent> {
    (
        arb_base_event(),
        arb_id(),
        arb_string(),
        arb_optional_string(),
    )
        .prop_map(|(base, tool_call_id, tool_call_name, parent_message_id)| {
            ToolCallStartEvent {
                base,
                tool_call_id,
                tool_call_name,
                parent_message_id,
            }
        })
}

fn arb_tool_call_args_event() -> impl Strategy<Value = ToolCallArgsEvent> {
    (arb_base_event(), arb_id(), arb_string()).prop_map(|(base, tool_call_id, delta)| {
        ToolCallArgsEvent {
            base,
            tool_call_id,
            delta,
        }
    })
}

fn arb_tool_call_end_event() -> impl Strategy<Value = ToolCallEndEvent> {
    (arb_base_event(), arb_id())
        .prop_map(|(base, tool_call_id)| ToolCallEndEvent { base, tool_call_id })
}

fn arb_tool_call_chunk_event() -> impl Strategy<Value = ToolCallChunkEvent> {
    (
        arb_base_event(),
        arb_optional_string(),
        arb_optional_string(),
        arb_optional_string(),
        arb_optional_string(),
    )
        .prop_map(
            |(base, tool_call_id, tool_call_name, parent_message_id, delta)| ToolCallChunkEvent {
                base,
                tool_call_id,
                tool_call_name,
                parent_message_id,
                delta,
            },
        )
}

fn arb_tool_call_result_event() -> impl Strategy<Value = ToolCallResultEvent> {
    (
        arb_base_event(),
        arb_id(),
        arb_id(),
        arb_string(),
        proptest::option::of(arb_tool_result_role()),
    )
        .prop_map(
            |(base, message_id, tool_call_id, content, role)| ToolCallResultEvent {
                base,
                message_id,
                tool_call_id,
                content,
                role,
            },
        )
}

fn arb_state_snapshot_event() -> impl Strategy<Value = StateSnapshotEvent> {
    (arb_base_event(), arb_json_value())
        .prop_map(|(base, snapshot)| StateSnapshotEvent { base, snapshot })
}

fn arb_state_delta_event() -> impl Strategy<Value = StateDeltaEvent> {
    (
        arb_base_event(),
        proptest::collection::vec(arb_json_value(), 0..4),
    )
        .prop_map(|(base, delta)| StateDeltaEvent { base, delta })
}

fn arb_messages_snapshot_event() -> impl Strategy<Value = MessagesSnapshotEvent> {
    (
        arb_base_event(),
        proptest::collection::vec(arb_message(), 0..3),
    )
        .prop_map(|(base, messages)| MessagesSnapshotEvent { base, messages })
}

fn arb_activity_snapshot_event() -> impl Strategy<Value = ActivitySnapshotEvent> {
    (
        arb_base_event(),
        arb_id(),
        arb_string(),
        arb_json_value(),
        any::<bool>(),
    )
        .prop_map(|(base, message_id, activity_type, content, replace)| {
            ActivitySnapshotEvent {
                base,
                message_id,
                activity_type,
                content,
                replace,
            }
        })
}

fn arb_activity_delta_event() -> impl Strategy<Value = ActivityDeltaEvent> {
    (
        arb_base_event(),
        arb_id(),
        arb_string(),
        proptest::collection::vec(arb_json_value(), 0..4),
    )
        .prop_map(
            |(base, message_id, activity_type, patch)| ActivityDeltaEvent {
                base,
                message_id,
                activity_type,
                patch,
            },
        )
}

fn arb_reasoning_start_event() -> impl Strategy<Value = ReasoningStartEvent> {
    (arb_base_event(), arb_id())
        .prop_map(|(base, message_id)| ReasoningStartEvent { base, message_id })
}

fn arb_reasoning_message_start_event() -> impl Strategy<Value = ReasoningMessageStartEvent> {
    (arb_base_event(), arb_id(), arb_reasoning_role()).prop_map(|(base, message_id, role)| {
        ReasoningMessageStartEvent {
            base,
            message_id,
            role,
        }
    })
}

fn arb_reasoning_message_content_event() -> impl Strategy<Value = ReasoningMessageContentEvent> {
    (arb_base_event(), arb_id(), arb_string()).prop_map(|(base, message_id, delta)| {
        ReasoningMessageContentEvent {
            base,
            message_id,
            delta,
        }
    })
}

fn arb_reasoning_message_end_event() -> impl Strategy<Value = ReasoningMessageEndEvent> {
    (arb_base_event(), arb_id())
        .prop_map(|(base, message_id)| ReasoningMessageEndEvent { base, message_id })
}

fn arb_reasoning_message_chunk_event() -> impl Strategy<Value = ReasoningMessageChunkEvent> {
    (
        arb_base_event(),
        arb_optional_string(),
        arb_optional_string(),
    )
        .prop_map(|(base, message_id, delta)| ReasoningMessageChunkEvent {
            base,
            message_id,
            delta,
        })
}

fn arb_reasoning_end_event() -> impl Strategy<Value = ReasoningEndEvent> {
    (arb_base_event(), arb_id())
        .prop_map(|(base, message_id)| ReasoningEndEvent { base, message_id })
}

fn arb_reasoning_encrypted_value_event() -> impl Strategy<Value = ReasoningEncryptedValueEvent> {
    (
        arb_base_event(),
        arb_reasoning_encrypted_value_subtype(),
        arb_id(),
        arb_string(),
    )
        .prop_map(
            |(base, subtype, entity_id, encrypted_value)| ReasoningEncryptedValueEvent {
                base,
                subtype,
                entity_id,
                encrypted_value,
            },
        )
}

fn arb_raw_event() -> impl Strategy<Value = RawEvent> {
    (arb_base_event(), arb_json_value(), arb_optional_string()).prop_map(|(base, event, source)| {
        RawEvent {
            base,
            event,
            source,
        }
    })
}

fn arb_custom_event() -> impl Strategy<Value = CustomEvent> {
    (arb_base_event(), arb_string(), arb_json_value()).prop_map(|(base, name, value)| CustomEvent {
        base,
        name,
        value,
    })
}

// --- Top-level Event strategy ---

fn arb_event() -> impl Strategy<Value = Event> {
    prop_oneof![
        arb_text_message_start_event().prop_map(Event::TextMessageStart),
        arb_text_message_content_event().prop_map(Event::TextMessageContent),
        arb_text_message_end_event().prop_map(Event::TextMessageEnd),
        arb_text_message_chunk_event().prop_map(Event::TextMessageChunk),
        arb_thinking_text_message_start_event().prop_map(Event::ThinkingTextMessageStart),
        arb_thinking_text_message_content_event().prop_map(Event::ThinkingTextMessageContent),
        arb_thinking_text_message_end_event().prop_map(Event::ThinkingTextMessageEnd),
        arb_tool_call_start_event().prop_map(Event::ToolCallStart),
        arb_tool_call_args_event().prop_map(Event::ToolCallArgs),
        arb_tool_call_end_event().prop_map(Event::ToolCallEnd),
        arb_tool_call_chunk_event().prop_map(Event::ToolCallChunk),
        arb_tool_call_result_event().prop_map(Event::ToolCallResult),
        arb_thinking_start_event().prop_map(Event::ThinkingStart),
        arb_thinking_end_event().prop_map(Event::ThinkingEnd),
        arb_state_snapshot_event().prop_map(Event::StateSnapshot),
        arb_state_delta_event().prop_map(Event::StateDelta),
        arb_messages_snapshot_event().prop_map(Event::MessagesSnapshot),
        arb_activity_snapshot_event().prop_map(Event::ActivitySnapshot),
        arb_activity_delta_event().prop_map(Event::ActivityDelta),
        arb_raw_event().prop_map(Event::Raw),
        arb_custom_event().prop_map(Event::Custom),
        arb_run_started_event().prop_map(Event::RunStarted),
        arb_run_finished_event().prop_map(Event::RunFinished),
        arb_run_error_event().prop_map(Event::RunError),
        arb_step_started_event().prop_map(Event::StepStarted),
        arb_step_finished_event().prop_map(Event::StepFinished),
        arb_reasoning_start_event().prop_map(Event::ReasoningStart),
        arb_reasoning_message_start_event().prop_map(Event::ReasoningMessageStart),
        arb_reasoning_message_content_event().prop_map(Event::ReasoningMessageContent),
        arb_reasoning_message_end_event().prop_map(Event::ReasoningMessageEnd),
        arb_reasoning_message_chunk_event().prop_map(Event::ReasoningMessageChunk),
        arb_reasoning_end_event().prop_map(Event::ReasoningEnd),
        arb_reasoning_encrypted_value_event().prop_map(Event::ReasoningEncryptedValue),
    ]
}

// --- Property Test ---

proptest! {
    /// Property 10: SSE Frame Format Round-Trip
    ///
    /// For any valid Event, the EventEncoder output SHALL match the pattern
    /// `data: {valid_json}\n\n` where the JSON portion is compact (no newlines
    /// or indentation) and deserializes back to an equal Event value.
    ///
    /// **Validates: Requirements 6.1, 6.3, 6.4**
    #[test]
    fn sse_frame_round_trip(event in arb_event()) {
        let encoder = EventEncoder::new(None);
        let frame = encoder.encode(&event);

        // Requirement 6.1: frame format is `data: {json}\n\n`
        prop_assert!(
            frame.starts_with("data: "),
            "Frame must start with 'data: ', got: {:?}",
            &frame[..frame.len().min(20)]
        );
        prop_assert!(
            frame.ends_with("\n\n"),
            "Frame must end with double newline, got: {:?}",
            &frame[frame.len().saturating_sub(10)..]
        );

        // Extract the JSON portion
        let json_str = frame
            .strip_prefix("data: ")
            .expect("already checked prefix")
            .strip_suffix("\n\n")
            .expect("already checked suffix");

        // Requirement 6.3: JSON is compact (no internal newlines or indentation)
        // Compact JSON (serde_json::to_string) never contains newlines.
        // Pretty-printed JSON (serde_json::to_string_pretty) always does.
        prop_assert!(
            !json_str.contains('\n'),
            "JSON portion must not contain newlines (must be compact): {:?}",
            json_str
        );

        // Requirement 6.4: JSON deserializes back to an equal Event value
        let deserialized: Event = serde_json::from_str(json_str)
            .expect("JSON portion must be valid and deserializable");
        prop_assert_eq!(&event, &deserialized);
    }
}
