//! Property-based tests for the run pipeline.
//!
//! **Property 7: Run Framing Invariant**
//! **Property 12: Protocol Violation Terminates Stream**
//! **Validates: Requirements 10.1, 10.2, 10.3, 10.4, 10.6**
//!
//! Property 7: For any Agent implementation and valid RunAgentInput, the event
//! stream produced by `run_agent()` SHALL begin with RUN_STARTED and end with
//! either RUN_FINISHED or RUN_ERROR, with no events emitted after the terminal event.
//!
//! Property 12: For any agent that emits events in invalid order, the pipeline
//! SHALL terminate the stream with a RUN_ERROR event containing code
//! `"AGUI_PROTOCOL_VIOLATION"`, overriding any agent outcome.

use std::sync::Arc;

use ag_ui_protocol::*;
use ag_ui_server::{
    Agent, AgentError, EventEmitter, PROTOCOL_VIOLATION_CODE, RunOutcome, run_agent,
};
use futures_util::StreamExt;
use proptest::prelude::*;

// =============================================================================
// Property 7: Run Framing Invariant (proptest with block_on)
// =============================================================================

// --- Agent implementations ---

/// Agent that emits nothing (immediate success).
struct EmptyAgent;

impl Agent for EmptyAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        _emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        Ok(RunOutcome::success())
    }
}

/// Agent that emits a configurable number of text message triples.
struct TextAgent {
    message_count: usize,
    deltas_per_message: usize,
    delta_content: String,
}

impl Agent for TextAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        for i in 0..self.message_count {
            let id = format!("msg-{i}");
            emitter
                .emit(TextMessageStartEvent {
                    base: BaseEvent::default(),
                    message_id: id.clone(),
                    role: TextMessageRole::Assistant,
                    name: None,
                })
                .await?;
            for _ in 0..self.deltas_per_message {
                emitter
                    .emit(TextMessageContentEvent {
                        base: BaseEvent::default(),
                        message_id: id.clone(),
                        delta: self.delta_content.clone(),
                    })
                    .await?;
            }
            emitter
                .emit(TextMessageEndEvent {
                    base: BaseEvent::default(),
                    message_id: id,
                })
                .await?;
        }
        Ok(RunOutcome::success())
    }
}

/// Agent that returns an error with configurable message and code.
struct ErrorAgent {
    message: String,
    code: String,
}

impl Agent for ErrorAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        _emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        Err(AgentError::with_code(&self.message, &self.code))
    }
}

/// Agent that returns an interrupt outcome.
struct InterruptAgent {
    interrupt_count: usize,
}

impl Agent for InterruptAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        _emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        let interrupts: Vec<Interrupt> = (0..self.interrupt_count)
            .map(|i| Interrupt {
                id: format!("int-{i}"),
                reason: "test".into(),
                message: None,
                tool_call_id: None,
                response_schema: None,
                expires_at: None,
                metadata: None,
            })
            .collect();
        Ok(RunOutcome::Interrupt(interrupts))
    }
}

/// Agent that emits tool calls with configurable arg chunks.
struct ToolCallAgent {
    tool_name: String,
    arg_chunks: Vec<String>,
}

impl Agent for ToolCallAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        let id = "tc-0".to_string();
        emitter
            .emit(ToolCallStartEvent {
                base: BaseEvent::default(),
                tool_call_id: id.clone(),
                tool_call_name: self.tool_name.clone(),
                parent_message_id: None,
            })
            .await?;
        for chunk in &self.arg_chunks {
            emitter
                .emit(ToolCallArgsEvent {
                    base: BaseEvent::default(),
                    tool_call_id: id.clone(),
                    delta: chunk.clone(),
                })
                .await?;
        }
        emitter
            .emit(ToolCallEndEvent {
                base: BaseEvent::default(),
                tool_call_id: id,
            })
            .await?;
        Ok(RunOutcome::success())
    }
}

/// Agent that emits state snapshots and custom events (passthrough).
struct PassthroughAgent {
    snapshot_count: usize,
    custom_count: usize,
}

impl Agent for PassthroughAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        for _ in 0..self.snapshot_count {
            emitter
                .emit(StateSnapshotEvent {
                    base: BaseEvent::default(),
                    snapshot: serde_json::json!({"key": "value"}),
                })
                .await?;
        }
        for i in 0..self.custom_count {
            emitter
                .emit(CustomEvent {
                    base: BaseEvent::default(),
                    name: format!("custom-{i}"),
                    value: serde_json::Value::Null,
                })
                .await?;
        }
        Ok(RunOutcome::success())
    }
}

/// Agent that returns a result value.
struct ResultAgent {
    result: serde_json::Value,
}

impl Agent for ResultAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        _emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        Ok(RunOutcome::with_result(self.result.clone()))
    }
}

// --- Helper to collect events from a specific agent type ---

/// Run the pipeline for a given agent variant and input, collecting all events.
/// Since Agent is not dyn-compatible, we use an enum dispatch approach.
#[derive(Debug, Clone)]
enum AgentVariant {
    Empty,
    Text {
        message_count: usize,
        deltas_per_message: usize,
        delta_content: String,
    },
    Error {
        message: String,
        code: String,
    },
    Interrupt {
        interrupt_count: usize,
    },
    ToolCall {
        tool_name: String,
        arg_chunks: Vec<String>,
    },
    Passthrough {
        snapshot_count: usize,
        custom_count: usize,
    },
    Result {
        result: serde_json::Value,
    },
}

/// Execute the pipeline with the given agent variant and return events.
async fn run_variant(variant: &AgentVariant, input: RunAgentInput) -> Vec<Event> {
    match variant {
        AgentVariant::Empty => run_agent(Arc::new(EmptyAgent), input).collect().await,
        AgentVariant::Text {
            message_count,
            deltas_per_message,
            delta_content,
        } => {
            run_agent(
                Arc::new(TextAgent {
                    message_count: *message_count,
                    deltas_per_message: *deltas_per_message,
                    delta_content: delta_content.clone(),
                }),
                input,
            )
            .collect()
            .await
        }
        AgentVariant::Error { message, code } => {
            run_agent(
                Arc::new(ErrorAgent {
                    message: message.clone(),
                    code: code.clone(),
                }),
                input,
            )
            .collect()
            .await
        }
        AgentVariant::Interrupt { interrupt_count } => {
            run_agent(
                Arc::new(InterruptAgent {
                    interrupt_count: *interrupt_count,
                }),
                input,
            )
            .collect()
            .await
        }
        AgentVariant::ToolCall {
            tool_name,
            arg_chunks,
        } => {
            run_agent(
                Arc::new(ToolCallAgent {
                    tool_name: tool_name.clone(),
                    arg_chunks: arg_chunks.clone(),
                }),
                input,
            )
            .collect()
            .await
        }
        AgentVariant::Passthrough {
            snapshot_count,
            custom_count,
        } => {
            run_agent(
                Arc::new(PassthroughAgent {
                    snapshot_count: *snapshot_count,
                    custom_count: *custom_count,
                }),
                input,
            )
            .collect()
            .await
        }
        AgentVariant::Result { result } => {
            run_agent(
                Arc::new(ResultAgent {
                    result: result.clone(),
                }),
                input,
            )
            .collect()
            .await
        }
    }
}

// --- Strategies for Property 7 ---

fn arb_delta_content() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 ]{1,20}"
}

fn arb_run_agent_input() -> impl Strategy<Value = RunAgentInput> {
    ("[a-z0-9]{4,12}", "[a-z0-9]{4,12}").prop_map(|(thread_id, run_id)| {
        serde_json::from_value(serde_json::json!({
            "threadId": thread_id,
            "runId": run_id,
        }))
        .unwrap()
    })
}

fn arb_agent_variant() -> impl Strategy<Value = AgentVariant> {
    prop_oneof![
        Just(AgentVariant::Empty),
        (1..4usize, 1..5usize, arb_delta_content()).prop_map(
            |(message_count, deltas_per_message, delta_content)| AgentVariant::Text {
                message_count,
                deltas_per_message,
                delta_content,
            }
        ),
        (arb_delta_content(), "[A-Z_]{3,10}")
            .prop_map(|(message, code)| AgentVariant::Error { message, code }),
        (1..4usize).prop_map(|interrupt_count| AgentVariant::Interrupt { interrupt_count }),
        (
            "[a-z_]{3,10}",
            proptest::collection::vec(arb_delta_content(), 1..4)
        )
            .prop_map(|(tool_name, arg_chunks)| AgentVariant::ToolCall {
                tool_name,
                arg_chunks,
            }),
        (0..3usize, 0..3usize).prop_map(|(snapshot_count, custom_count)| {
            AgentVariant::Passthrough {
                snapshot_count,
                custom_count,
            }
        }),
        Just(AgentVariant::Result {
            result: serde_json::json!({"answer": 42}),
        }),
    ]
}

// --- Property 7 Test ---

proptest! {
    /// Property 7: Run Framing Invariant
    ///
    /// For any Agent implementation and valid RunAgentInput, the event stream
    /// produced by `run_agent()` SHALL begin with RUN_STARTED and end with either
    /// RUN_FINISHED or RUN_ERROR, with no events emitted after the terminal event.
    ///
    /// **Validates: Requirements 10.1, 10.2, 10.3, 10.4, 10.6**
    #[test]
    fn run_framing_invariant(
        variant in arb_agent_variant(),
        input in arb_run_agent_input(),
    ) {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let events: Vec<Event> = rt.block_on(run_variant(&variant, input));

        // Stream must not be empty
        prop_assert!(
            !events.is_empty(),
            "Event stream must not be empty for variant: {:?}",
            variant
        );

        // First event must be RUN_STARTED (Requirement 10.1)
        prop_assert!(
            matches!(&events[0], Event::RunStarted(_)),
            "First event must be RUN_STARTED for variant: {:?}, got: {:?}",
            variant,
            &events[0]
        );

        // Last event must be RUN_FINISHED or RUN_ERROR (Requirements 10.2, 10.3, 10.4)
        let last = events.last().unwrap();
        prop_assert!(
            matches!(last, Event::RunFinished(_) | Event::RunError(_)),
            "Last event must be RUN_FINISHED or RUN_ERROR for variant: {:?}, got: {:?}",
            variant,
            last
        );

        // No events after the terminal event: exactly one terminal and it's the last
        let terminal_positions: Vec<usize> = events
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e, Event::RunFinished(_) | Event::RunError(_)))
            .map(|(i, _)| i)
            .collect();

        prop_assert_eq!(
            terminal_positions.len(), 1,
            "Expected exactly 1 terminal event for variant {:?}, found {} at positions {:?}",
            variant, terminal_positions.len(), terminal_positions
        );

        prop_assert_eq!(
            terminal_positions[0], events.len() - 1,
            "Terminal event must be the last event for variant {:?}, found at {} of {}",
            variant, terminal_positions[0], events.len()
        );
    }
}

// =============================================================================
// Property 12: Protocol Violation Terminates Stream
// =============================================================================

// --- Misbehaving agent implementations ---

/// Agent that emits TEXT_MESSAGE_CONTENT without a preceding TEXT_MESSAGE_START.
struct OrphanContentAgent;

impl Agent for OrphanContentAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        emitter
            .emit(TextMessageContentEvent {
                base: BaseEvent::default(),
                message_id: "ghost".into(),
                delta: "orphan content".into(),
            })
            .await?;
        // These should never reach the output since the stream should be terminated:
        emitter
            .emit(TextMessageStartEvent {
                base: BaseEvent::default(),
                message_id: "m2".into(),
                role: TextMessageRole::Assistant,
                name: None,
            })
            .await?;
        Ok(RunOutcome::success())
    }
}

/// Agent that emits TEXT_MESSAGE_END without a preceding TEXT_MESSAGE_START.
struct OrphanEndAgent;

impl Agent for OrphanEndAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        emitter
            .emit(TextMessageEndEvent {
                base: BaseEvent::default(),
                message_id: "ghost".into(),
            })
            .await?;
        Ok(RunOutcome::success())
    }
}

/// Agent that emits TOOL_CALL_ARGS without a preceding TOOL_CALL_START.
struct OrphanToolArgsAgent;

impl Agent for OrphanToolArgsAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        emitter
            .emit(ToolCallArgsEvent {
                base: BaseEvent::default(),
                tool_call_id: "ghost-tc".into(),
                delta: "orphan".into(),
            })
            .await?;
        Ok(RunOutcome::success())
    }
}

/// Agent that emits THINKING_END without THINKING_START.
struct OrphanThinkingEndAgent;

impl Agent for OrphanThinkingEndAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        emitter
            .emit(ThinkingEndEvent {
                base: BaseEvent::default(),
            })
            .await?;
        Ok(RunOutcome::success())
    }
}

/// Agent that starts a text message but doesn't end it before succeeding
/// (leaves open message — RUN_FINISHED will be rejected by verifier).
struct OpenMessageAgent;

impl Agent for OpenMessageAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        emitter
            .emit(TextMessageStartEvent {
                base: BaseEvent::default(),
                message_id: "open-msg".into(),
                role: TextMessageRole::Assistant,
                name: None,
            })
            .await?;
        // Intentionally not ending the message
        Ok(RunOutcome::success())
    }
}

/// Agent that starts a tool call but doesn't end it before succeeding.
struct OpenToolCallAgent;

impl Agent for OpenToolCallAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        emitter
            .emit(ToolCallStartEvent {
                base: BaseEvent::default(),
                tool_call_id: "open-tc".into(),
                tool_call_name: "search".into(),
                parent_message_id: None,
            })
            .await?;
        // Intentionally not ending the tool call
        Ok(RunOutcome::success())
    }
}

// --- Helper for violation assertions ---

fn make_input() -> RunAgentInput {
    serde_json::from_value(serde_json::json!({"threadId": "t1", "runId": "r1"})).unwrap()
}

/// Verify that a violation stream:
/// 1. Starts with RUN_STARTED
/// 2. Ends with RUN_ERROR containing AGUI_PROTOCOL_VIOLATION code
/// 3. Has no events after the terminal
fn assert_violation_invariants(events: &[Event], description: &str) {
    assert!(
        !events.is_empty(),
        "Event stream must not be empty for: {description}"
    );

    assert!(
        matches!(&events[0], Event::RunStarted(_)),
        "First event must be RUN_STARTED for: {description}, got: {:?}",
        &events[0]
    );

    let last = events.last().unwrap();
    match last {
        Event::RunError(e) => {
            assert_eq!(
                e.code.as_deref(),
                Some(PROTOCOL_VIOLATION_CODE),
                "RUN_ERROR must have code AGUI_PROTOCOL_VIOLATION for: {description}, got: {:?}",
                e.code
            );
        }
        other => panic!(
            "Last event must be RUN_ERROR with PROTOCOL_VIOLATION for: {description}, got: {other:?}"
        ),
    }

    // No events after the terminal RUN_ERROR
    let error_idx = events
        .iter()
        .position(|e| matches!(e, Event::RunError(_)))
        .unwrap();
    assert_eq!(
        error_idx,
        events.len() - 1,
        "No events should follow RUN_ERROR for: {description}"
    );
}

// --- Property 12 Tests (explicit agent variants covering different violation patterns) ---

#[tokio::test]
async fn violation_orphan_content() {
    let events: Vec<Event> = run_agent(Arc::new(OrphanContentAgent), make_input())
        .collect()
        .await;
    assert_violation_invariants(&events, "orphan TEXT_MESSAGE_CONTENT");
}

#[tokio::test]
async fn violation_orphan_end() {
    let events: Vec<Event> = run_agent(Arc::new(OrphanEndAgent), make_input())
        .collect()
        .await;
    assert_violation_invariants(&events, "orphan TEXT_MESSAGE_END");
}

#[tokio::test]
async fn violation_orphan_tool_args() {
    let events: Vec<Event> = run_agent(Arc::new(OrphanToolArgsAgent), make_input())
        .collect()
        .await;
    assert_violation_invariants(&events, "orphan TOOL_CALL_ARGS");
}

#[tokio::test]
async fn violation_orphan_thinking_end() {
    let events: Vec<Event> = run_agent(Arc::new(OrphanThinkingEndAgent), make_input())
        .collect()
        .await;
    assert_violation_invariants(&events, "orphan THINKING_END");
}

#[tokio::test]
async fn violation_open_message_on_finish() {
    let events: Vec<Event> = run_agent(Arc::new(OpenMessageAgent), make_input())
        .collect()
        .await;
    assert_violation_invariants(&events, "open message at RUN_FINISHED");
}

#[tokio::test]
async fn violation_open_tool_call_on_finish() {
    let events: Vec<Event> = run_agent(Arc::new(OpenToolCallAgent), make_input())
        .collect()
        .await;
    assert_violation_invariants(&events, "open tool call at RUN_FINISHED");
}
