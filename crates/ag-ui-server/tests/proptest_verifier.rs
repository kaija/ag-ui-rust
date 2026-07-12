//! Property-based tests for EventVerifier.
//!
//! **Property 8: Verifier Accepts All Valid Sequences**
//! **Property 9: Verifier Rejects Invalid Sequences**
//! **Validates: Requirements 7.1, 7.2, 7.3, 7.4, 7.5, 7.7, 7.8**
//!
//! Property 8 builds structurally-valid event sequences (proper start/end pairing,
//! lifecycle framing) and verifies the EventVerifier accepts every event.
//!
//! Property 9 generates a valid prefix then injects a specific protocol violation,
//! asserting the verifier rejects it.

use ag_ui_protocol::*;
use ag_ui_server::EventVerifier;
use proptest::prelude::*;

// --- Helpers ----------------------------------------------------------------

fn arb_id() -> impl Strategy<Value = String> {
    "[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}"
}

fn arb_step_name() -> impl Strategy<Value = String> {
    "[a-z]{3,8}"
}

fn base() -> BaseEvent {
    BaseEvent::default()
}

fn run_started() -> Event {
    Event::RunStarted(RunStartedEvent {
        base: base(),
        thread_id: "t".into(),
        run_id: "r".into(),
        parent_run_id: None,
        input: None,
    })
}

fn run_finished() -> Event {
    Event::RunFinished(RunFinishedEvent {
        base: base(),
        thread_id: "t".into(),
        run_id: "r".into(),
        result: None,
        outcome: None,
    })
}

// --- Valid sequence building blocks ------------------------------------------

/// A complete text message triple: start, N content chunks, end.
fn arb_text_message_triple() -> impl Strategy<Value = Vec<Event>> {
    (arb_id(), proptest::collection::vec("[a-z ]{1,20}", 1..4)).prop_map(|(id, chunks)| {
        let mut events = vec![Event::TextMessageStart(TextMessageStartEvent {
            base: base(),
            message_id: id.clone(),
            role: TextMessageRole::Assistant,
            name: None,
        })];
        for chunk in chunks {
            events.push(Event::TextMessageContent(TextMessageContentEvent {
                base: base(),
                message_id: id.clone(),
                delta: chunk,
            }));
        }
        events.push(Event::TextMessageEnd(TextMessageEndEvent {
            base: base(),
            message_id: id,
        }));
        events
    })
}

/// A complete tool call triple: start, N arg chunks, end.
fn arb_tool_call_triple() -> impl Strategy<Value = Vec<Event>> {
    (
        arb_id(),
        "[a-z_]{3,10}",
        proptest::collection::vec("[a-z]{1,10}", 1..3),
    )
        .prop_map(|(id, name, arg_chunks)| {
            let mut events = vec![Event::ToolCallStart(ToolCallStartEvent {
                base: base(),
                tool_call_id: id.clone(),
                tool_call_name: name,
                parent_message_id: None,
            })];
            for chunk in arg_chunks {
                events.push(Event::ToolCallArgs(ToolCallArgsEvent {
                    base: base(),
                    tool_call_id: id.clone(),
                    delta: chunk,
                }));
            }
            events.push(Event::ToolCallEnd(ToolCallEndEvent {
                base: base(),
                tool_call_id: id,
            }));
            events
        })
}

/// A complete step pair: start, finish.
fn arb_step_pair() -> impl Strategy<Value = Vec<Event>> {
    arb_step_name().prop_map(|name| {
        vec![
            Event::StepStarted(StepStartedEvent {
                base: base(),
                step_name: name.clone(),
            }),
            Event::StepFinished(StepFinishedEvent {
                base: base(),
                step_name: name,
            }),
        ]
    })
}

/// A complete thinking block: start, optional thinking text message triple, end.
fn arb_thinking_block() -> impl Strategy<Value = Vec<Event>> {
    proptest::option::of("[a-z ]{1,20}").prop_map(|maybe_content| {
        let mut events = vec![Event::ThinkingStart(ThinkingStartEvent {
            base: base(),
            title: None,
        })];
        if let Some(content) = maybe_content {
            events.push(Event::ThinkingTextMessageStart(
                ThinkingTextMessageStartEvent { base: base() },
            ));
            events.push(Event::ThinkingTextMessageContent(
                ThinkingTextMessageContentEvent {
                    base: base(),
                    delta: content,
                },
            ));
            events.push(Event::ThinkingTextMessageEnd(ThinkingTextMessageEndEvent {
                base: base(),
            }));
        }
        events.push(Event::ThinkingEnd(ThinkingEndEvent { base: base() }));
        events
    })
}

/// Events that are allowed anywhere in an active run (passthrough).
fn arb_passthrough_event() -> impl Strategy<Value = Event> {
    prop_oneof![
        Just(Event::StateSnapshot(StateSnapshotEvent {
            base: base(),
            snapshot: serde_json::Value::Null,
        })),
        Just(Event::StateDelta(StateDeltaEvent {
            base: base(),
            delta: vec![],
        })),
        Just(Event::Custom(CustomEvent {
            base: base(),
            name: "ping".into(),
            value: serde_json::Value::Null,
        })),
        Just(Event::Raw(RawEvent {
            base: base(),
            event: serde_json::Value::Null,
            source: None,
        })),
    ]
}

/// A "body segment" is one of several valid event blocks within a run.
fn arb_body_segment() -> impl Strategy<Value = Vec<Event>> {
    prop_oneof![
        arb_text_message_triple(),
        arb_tool_call_triple(),
        arb_step_pair(),
        arb_thinking_block(),
        arb_passthrough_event().prop_map(|e| vec![e]),
    ]
}

/// Build a complete valid sequence: RUN_STARTED + body segments + RUN_FINISHED.
fn arb_valid_sequence() -> impl Strategy<Value = Vec<Event>> {
    proptest::collection::vec(arb_body_segment(), 0..5).prop_map(|segments| {
        let mut seq = vec![run_started()];
        for segment in segments {
            seq.extend(segment);
        }
        seq.push(run_finished());
        seq
    })
}

// --- Violation injectors ----------------------------------------------------

/// Types of protocol violations we can inject.
#[derive(Debug, Clone)]
enum Violation {
    /// TEXT_MESSAGE_CONTENT with a message_id that was never started.
    ContentWithoutStart,
    /// RUN_FINISHED while a message is still open.
    FinishWithOpenMessage,
    /// An event after RUN_ERROR.
    EventAfterError,
    /// THINKING_END without THINKING_START.
    ThinkingEndWithoutStart,
}

fn arb_violation() -> impl Strategy<Value = Violation> {
    prop_oneof![
        Just(Violation::ContentWithoutStart),
        Just(Violation::FinishWithOpenMessage),
        Just(Violation::EventAfterError),
        Just(Violation::ThinkingEndWithoutStart),
    ]
}

/// Generate an invalid sequence: valid prefix + injected violation.
fn arb_invalid_sequence() -> impl Strategy<Value = Vec<Event>> {
    (arb_violation(), arb_id()).prop_map(|(violation, ghost_id)| match violation {
        Violation::ContentWithoutStart => {
            // Valid prefix: just RUN_STARTED, then content with unknown message_id.
            vec![
                run_started(),
                Event::TextMessageContent(TextMessageContentEvent {
                    base: base(),
                    message_id: ghost_id,
                    delta: "orphan".into(),
                }),
            ]
        }
        Violation::FinishWithOpenMessage => {
            // Start a message, then immediately try to finish the run.
            vec![
                run_started(),
                Event::TextMessageStart(TextMessageStartEvent {
                    base: base(),
                    message_id: ghost_id,
                    role: TextMessageRole::Assistant,
                    name: None,
                }),
                run_finished(),
            ]
        }
        Violation::EventAfterError => {
            // After RUN_ERROR, no further events are allowed.
            vec![
                run_started(),
                Event::RunError(RunErrorEvent {
                    base: base(),
                    message: "boom".into(),
                    code: None,
                }),
                // This should be rejected:
                Event::Custom(CustomEvent {
                    base: base(),
                    name: "late".into(),
                    value: serde_json::Value::Null,
                }),
            ]
        }
        Violation::ThinkingEndWithoutStart => {
            // THINKING_END without a prior THINKING_START.
            vec![
                run_started(),
                Event::ThinkingEnd(ThinkingEndEvent { base: base() }),
            ]
        }
    })
}

// --- Property Tests ---------------------------------------------------------

proptest! {
    /// Property 8: Verifier Accepts All Valid Sequences
    ///
    /// For any event sequence that follows the protocol ordering rules (proper
    /// start/end pairing, lifecycle framing), the EventVerifier SHALL accept
    /// every event without error.
    ///
    /// **Validates: Requirements 7.1, 7.2, 7.3, 7.4, 7.5, 7.7, 7.8**
    #[test]
    fn verifier_accepts_all_valid_sequences(seq in arb_valid_sequence()) {
        let mut verifier = EventVerifier::default();
        for (i, event) in seq.iter().enumerate() {
            let result = verifier.check(event);
            prop_assert!(
                result.is_ok(),
                "Verifier rejected valid event at index {}: {:?}\nEvent: {:?}\nFull sequence: {:?}",
                i,
                result.unwrap_err(),
                event,
                seq,
            );
        }
    }

    /// Property 9: Verifier Rejects Invalid Sequences
    ///
    /// For any event sequence that violates protocol ordering (content without
    /// start, finish with open entities, events after terminal error, thinking
    /// end without start), the EventVerifier SHALL return a VerifyError.
    ///
    /// **Validates: Requirements 7.1, 7.2, 7.3, 7.4, 7.5, 7.7, 7.8**
    #[test]
    fn verifier_rejects_invalid_sequences(seq in arb_invalid_sequence()) {
        let mut verifier = EventVerifier::default();
        let mut found_error = false;
        for event in &seq {
            if let Err(_) = verifier.check(event) {
                found_error = true;
                break;
            }
        }
        prop_assert!(
            found_error,
            "Verifier should have rejected the invalid sequence but accepted all events: {:?}",
            seq,
        );
    }
}
