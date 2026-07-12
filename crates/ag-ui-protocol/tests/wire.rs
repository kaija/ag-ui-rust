use ag_ui_protocol::*;
use serde_json::json;

#[test]
fn message_wire_format_matches_reference_sdks() {
    let messages: Vec<Message> = vec![
        Message::User(UserMessage {
            id: "u1".into(),
            content: UserContent::Text("hello".into()),
            name: None,
            encrypted_value: None,
        }),
        Message::Assistant(AssistantMessage {
            id: "a1".into(),
            content: Some("hi".into()),
            name: None,
            tool_calls: Some(vec![ToolCall {
                id: "tc1".into(),
                call_type: ToolCallType::Function,
                function: FunctionCall {
                    name: "get_weather".into(),
                    arguments: "{\"city\":\"Taipei\"}".into(),
                },
                encrypted_value: None,
            }]),
            encrypted_value: None,
        }),
        Message::Tool(ToolMessage {
            id: "t1".into(),
            content: "sunny".into(),
            tool_call_id: "tc1".into(),
            error: None,
            encrypted_value: None,
        }),
    ];

    let expected = json!([
        { "role": "user", "id": "u1", "content": "hello" },
        { "role": "assistant", "id": "a1", "content": "hi",
          "toolCalls": [ { "id": "tc1", "type": "function",
              "function": { "name": "get_weather", "arguments": "{\"city\":\"Taipei\"}" } } ] },
        { "role": "tool", "id": "t1", "content": "sunny", "toolCallId": "tc1" }
    ]);

    assert_eq!(serde_json::to_value(&messages).unwrap(), expected);
    // Round-trip: deserialize the canonical JSON back into typed messages.
    let parsed: Vec<Message> = serde_json::from_value(expected).unwrap();
    assert_eq!(parsed, messages);
}

#[test]
fn multimodal_user_content_round_trips() {
    let wire = json!({
        "role": "user", "id": "u2",
        "content": [
            { "type": "text", "text": "what is this?" },
            { "type": "image",
              "source": { "type": "url", "value": "https://x.test/cat.png", "mimeType": "image/png" } }
        ]
    });
    let msg: Message = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(&msg).unwrap(), wire);
}

#[test]
fn run_agent_input_parses_canonical_client_payload() {
    let wire = json!({
        "threadId": "thread-1",
        "runId": "run-1",
        "state": { "counter": 1 },
        "messages": [ { "role": "user", "id": "u1", "content": "hi" } ],
        "tools": [ { "name": "get_weather", "description": "weather lookup",
                     "parameters": { "type": "object", "properties": {} } } ],
        "context": [ { "description": "locale", "value": "en-US" } ],
        "forwardedProps": {},
        "resume": [ { "interruptId": "int-1", "status": "resolved", "payload": { "approved": true } } ]
    });
    let input: RunAgentInput = serde_json::from_value(wire).unwrap();
    assert_eq!(input.thread_id, "thread-1");
    assert_eq!(input.run_id, "run-1");
    assert_eq!(input.messages.len(), 1);
    assert_eq!(input.tools[0].name, "get_weather");
    assert_eq!(
        input.resume.as_ref().unwrap()[0].status,
        ResumeStatus::Resolved
    );
}

#[test]
fn run_agent_input_tolerates_minimal_payload() {
    let wire = json!({ "threadId": "t", "runId": "r" });
    let input: RunAgentInput = serde_json::from_value(wire).unwrap();
    assert!(input.messages.is_empty());
    assert!(input.state.is_null());
}

#[test]
fn run_agent_input_ignores_unknown_fields() {
    let wire = json!({ "threadId": "t", "runId": "r", "futureField": 42, "nested": {"a": 1} });
    let input: RunAgentInput = serde_json::from_value(wire).unwrap();
    assert_eq!(input.thread_id, "t");
    assert_eq!(input.run_id, "r");
}

#[test]
fn event_wire_format_matches_reference_sdks() {
    use ag_ui_protocol::events::*;

    let cases: Vec<(Event, serde_json::Value)> = vec![
        (
            Event::RunStarted(RunStartedEvent {
                base: BaseEvent::default(),
                thread_id: "t1".into(),
                run_id: "r1".into(),
                parent_run_id: None,
                input: None,
            }),
            json!({ "type": "RUN_STARTED", "threadId": "t1", "runId": "r1" }),
        ),
        (
            Event::TextMessageStart(TextMessageStartEvent {
                base: BaseEvent {
                    timestamp: Some(1720000000000),
                    raw_event: None,
                },
                message_id: "m1".into(),
                role: TextMessageRole::Assistant,
                name: None,
            }),
            json!({ "type": "TEXT_MESSAGE_START", "timestamp": 1720000000000_i64,
                    "messageId": "m1", "role": "assistant" }),
        ),
        (
            Event::TextMessageContent(TextMessageContentEvent {
                base: BaseEvent::default(),
                message_id: "m1".into(),
                delta: "Hello".into(),
            }),
            json!({ "type": "TEXT_MESSAGE_CONTENT", "messageId": "m1", "delta": "Hello" }),
        ),
        (
            Event::ToolCallStart(ToolCallStartEvent {
                base: BaseEvent::default(),
                tool_call_id: "tc1".into(),
                tool_call_name: "get_weather".into(),
                parent_message_id: Some("m1".into()),
            }),
            json!({ "type": "TOOL_CALL_START", "toolCallId": "tc1",
                    "toolCallName": "get_weather", "parentMessageId": "m1" }),
        ),
        (
            Event::StateDelta(StateDeltaEvent {
                base: BaseEvent::default(),
                delta: vec![json!({ "op": "replace", "path": "/counter", "value": 2 })],
            }),
            json!({ "type": "STATE_DELTA",
                    "delta": [ { "op": "replace", "path": "/counter", "value": 2 } ] }),
        ),
        (
            Event::RunFinished(RunFinishedEvent {
                base: BaseEvent::default(),
                thread_id: "t1".into(),
                run_id: "r1".into(),
                result: None,
                outcome: Some(RunFinishedOutcome::Interrupt {
                    interrupts: vec![ag_ui_protocol::Interrupt {
                        id: "int-1".into(),
                        reason: "approval".into(),
                        message: None,
                        tool_call_id: None,
                        response_schema: None,
                        expires_at: None,
                        metadata: None,
                    }],
                }),
            }),
            json!({ "type": "RUN_FINISHED", "threadId": "t1", "runId": "r1",
                    "outcome": { "type": "interrupt",
                        "interrupts": [ { "id": "int-1", "reason": "approval" } ] } }),
        ),
        (
            Event::ReasoningEncryptedValue(ReasoningEncryptedValueEvent {
                base: BaseEvent::default(),
                subtype: ReasoningEncryptedValueSubtype::ToolCall,
                entity_id: "tc1".into(),
                encrypted_value: "opaque".into(),
            }),
            json!({ "type": "REASONING_ENCRYPTED_VALUE", "subtype": "tool-call",
                    "entityId": "tc1", "encryptedValue": "opaque" }),
        ),
        (
            Event::ActivitySnapshot(ActivitySnapshotEvent {
                base: BaseEvent::default(),
                message_id: "act1".into(),
                activity_type: "search".into(),
                content: json!({ "query": "rust" }),
                replace: true,
            }),
            json!({ "type": "ACTIVITY_SNAPSHOT", "messageId": "act1",
                    "activityType": "search", "content": { "query": "rust" }, "replace": true }),
        ),
    ];

    for (event, expected) in cases {
        let serialized = serde_json::to_value(&event).unwrap();
        assert_eq!(serialized, expected, "serialize mismatch for {expected}");
        let parsed: Event = serde_json::from_value(expected.clone()).unwrap();
        assert_eq!(parsed, event, "deserialize mismatch for {expected}");
    }
}

#[test]
fn all_33_event_type_tags_deserialize() {
    use ag_ui_protocol::events::*;

    let tags = [
        "TEXT_MESSAGE_START",
        "TEXT_MESSAGE_CONTENT",
        "TEXT_MESSAGE_END",
        "TEXT_MESSAGE_CHUNK",
        "THINKING_TEXT_MESSAGE_START",
        "THINKING_TEXT_MESSAGE_CONTENT",
        "THINKING_TEXT_MESSAGE_END",
        "TOOL_CALL_START",
        "TOOL_CALL_ARGS",
        "TOOL_CALL_END",
        "TOOL_CALL_CHUNK",
        "TOOL_CALL_RESULT",
        "THINKING_START",
        "THINKING_END",
        "STATE_SNAPSHOT",
        "STATE_DELTA",
        "MESSAGES_SNAPSHOT",
        "ACTIVITY_SNAPSHOT",
        "ACTIVITY_DELTA",
        "RAW",
        "CUSTOM",
        "RUN_STARTED",
        "RUN_FINISHED",
        "RUN_ERROR",
        "STEP_STARTED",
        "STEP_FINISHED",
        "REASONING_START",
        "REASONING_MESSAGE_START",
        "REASONING_MESSAGE_CONTENT",
        "REASONING_MESSAGE_END",
        "REASONING_MESSAGE_CHUNK",
        "REASONING_END",
        "REASONING_ENCRYPTED_VALUE",
    ];
    assert_eq!(tags.len(), 33);

    for tag in tags {
        let payload = match tag {
            "STATE_DELTA" => json!({
                "type": tag,
                "delta": [{"op": "add", "path": "/x", "value": 1}]
            }),
            "ACTIVITY_DELTA" => json!({
                "type": tag,
                "messageId": "m", "activityType": "a",
                "patch": [{"op": "add", "path": "/x", "value": 1}]
            }),
            "STATE_SNAPSHOT" => json!({
                "type": tag,
                "snapshot": {}
            }),
            "MESSAGES_SNAPSHOT" => json!({
                "type": tag,
                "messages": []
            }),
            "ACTIVITY_SNAPSHOT" => json!({
                "type": tag,
                "messageId": "m", "activityType": "a", "content": {}, "replace": true
            }),
            "RAW" => json!({
                "type": tag,
                "event": {}
            }),
            "CUSTOM" => json!({
                "type": tag,
                "name": "n", "value": {}
            }),
            "RUN_STARTED" => json!({
                "type": tag,
                "threadId": "t", "runId": "r"
            }),
            "RUN_FINISHED" => json!({
                "type": tag,
                "threadId": "t", "runId": "r"
            }),
            "RUN_ERROR" => json!({
                "type": tag,
                "message": "err"
            }),
            "STEP_STARTED" | "STEP_FINISHED" => json!({
                "type": tag,
                "stepName": "s"
            }),
            "TEXT_MESSAGE_START" => json!({
                "type": tag,
                "messageId": "m", "role": "assistant"
            }),
            "TEXT_MESSAGE_CONTENT" => json!({
                "type": tag,
                "messageId": "m", "delta": "d"
            }),
            "TEXT_MESSAGE_END" => json!({
                "type": tag,
                "messageId": "m"
            }),
            "TEXT_MESSAGE_CHUNK" => json!({
                "type": tag
            }),
            "THINKING_TEXT_MESSAGE_START" | "THINKING_TEXT_MESSAGE_END" => json!({
                "type": tag
            }),
            "THINKING_START" | "THINKING_END" => json!({
                "type": tag
            }),
            "THINKING_TEXT_MESSAGE_CONTENT" => json!({
                "type": tag,
                "delta": "d"
            }),
            "TOOL_CALL_START" => json!({
                "type": tag,
                "toolCallId": "tc", "toolCallName": "n"
            }),
            "TOOL_CALL_ARGS" => json!({
                "type": tag,
                "toolCallId": "tc", "delta": "d"
            }),
            "TOOL_CALL_END" => json!({
                "type": tag,
                "toolCallId": "tc"
            }),
            "TOOL_CALL_CHUNK" => json!({
                "type": tag
            }),
            "TOOL_CALL_RESULT" => json!({
                "type": tag,
                "messageId": "m", "toolCallId": "tc", "content": "c"
            }),
            "REASONING_START" | "REASONING_END" => json!({
                "type": tag,
                "messageId": "m"
            }),
            "REASONING_MESSAGE_START" => json!({
                "type": tag,
                "messageId": "m", "role": "reasoning"
            }),
            "REASONING_MESSAGE_CONTENT" => json!({
                "type": tag,
                "messageId": "m", "delta": "d"
            }),
            "REASONING_MESSAGE_END" => json!({
                "type": tag,
                "messageId": "m"
            }),
            "REASONING_MESSAGE_CHUNK" => json!({
                "type": tag
            }),
            "REASONING_ENCRYPTED_VALUE" => json!({
                "type": tag,
                "subtype": "message", "entityId": "e", "encryptedValue": "v"
            }),
            _ => panic!("unknown tag: {tag}"),
        };
        let parsed: Result<Event, _> = serde_json::from_value(payload.clone());
        assert!(
            parsed.is_ok(),
            "tag {tag} failed to deserialize: {:?}",
            parsed.err()
        );
    }
}

#[test]
fn run_finished_with_interrupt_outcome_serializes_correctly() {
    use ag_ui_protocol::events::*;

    let event = Event::RunFinished(RunFinishedEvent {
        base: BaseEvent::default(),
        thread_id: "thread-42".into(),
        run_id: "run-99".into(),
        result: None,
        outcome: Some(RunFinishedOutcome::Interrupt {
            interrupts: vec![
                ag_ui_protocol::Interrupt {
                    id: "int-1".into(),
                    reason: "need_approval".into(),
                    message: Some("Please confirm".into()),
                    tool_call_id: Some("tc-5".into()),
                    response_schema: None,
                    expires_at: None,
                    metadata: None,
                },
                ag_ui_protocol::Interrupt {
                    id: "int-2".into(),
                    reason: "clarification".into(),
                    message: None,
                    tool_call_id: None,
                    response_schema: None,
                    expires_at: None,
                    metadata: None,
                },
            ],
        }),
    });

    let wire = serde_json::to_value(&event).unwrap();
    assert_eq!(wire["type"], "RUN_FINISHED");
    assert_eq!(wire["threadId"], "thread-42");
    assert_eq!(wire["runId"], "run-99");
    assert_eq!(wire["outcome"]["type"], "interrupt");

    let interrupts = wire["outcome"]["interrupts"].as_array().unwrap();
    assert_eq!(interrupts.len(), 2);
    assert_eq!(interrupts[0]["id"], "int-1");
    assert_eq!(interrupts[0]["reason"], "need_approval");
    assert_eq!(interrupts[0]["message"], "Please confirm");
    assert_eq!(interrupts[0]["toolCallId"], "tc-5");
    assert_eq!(interrupts[1]["id"], "int-2");
    assert_eq!(interrupts[1]["reason"], "clarification");
    // Optional fields that are None should be absent
    assert!(interrupts[1].get("message").is_none());
    assert!(interrupts[1].get("toolCallId").is_none());

    // Round-trip
    let parsed: Event = serde_json::from_value(wire).unwrap();
    assert_eq!(parsed, event);
}

#[test]
fn base_event_fields_flatten_into_event_json() {
    use ag_ui_protocol::events::*;

    // With timestamp set
    let event = Event::TextMessageEnd(TextMessageEndEvent {
        base: BaseEvent {
            timestamp: Some(1720000000000),
            raw_event: Some(json!({ "original": "data" })),
        },
        message_id: "m1".into(),
    });

    let wire = serde_json::to_value(&event).unwrap();
    // BaseEvent fields should be flattened into the top-level object
    assert_eq!(wire["type"], "TEXT_MESSAGE_END");
    assert_eq!(wire["messageId"], "m1");
    assert_eq!(wire["timestamp"], 1720000000000_i64);
    assert_eq!(wire["rawEvent"], json!({ "original": "data" }));
    // Should NOT have a nested "base" object
    assert!(wire.get("base").is_none());

    // Without BaseEvent fields (default) — they should be omitted
    let event_no_base = Event::TextMessageEnd(TextMessageEndEvent {
        base: BaseEvent::default(),
        message_id: "m2".into(),
    });
    let wire_no_base = serde_json::to_value(&event_no_base).unwrap();
    assert_eq!(wire_no_base["type"], "TEXT_MESSAGE_END");
    assert_eq!(wire_no_base["messageId"], "m2");
    assert!(wire_no_base.get("timestamp").is_none());
    assert!(wire_no_base.get("rawEvent").is_none());

    // Round-trip with BaseEvent fields
    let parsed: Event = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(parsed, event);
}
