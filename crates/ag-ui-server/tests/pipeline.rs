use std::sync::Arc;

use ag_ui_protocol::*;
use ag_ui_server::{Agent, AgentError, EventEmitter, RunOutcome, run_agent};
use futures_util::StreamExt;

struct HelloAgent;

impl Agent for HelloAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        emitter
            .emit(TextMessageStartEvent {
                base: BaseEvent::default(),
                message_id: "m1".into(),
                role: TextMessageRole::Assistant,
                name: None,
            })
            .await?;
        emitter
            .emit(TextMessageContentEvent {
                base: BaseEvent::default(),
                message_id: "m1".into(),
                delta: "Hello world!".into(),
            })
            .await?;
        emitter
            .emit(TextMessageEndEvent {
                base: BaseEvent::default(),
                message_id: "m1".into(),
            })
            .await?;
        Ok(RunOutcome::success())
    }
}

struct FailingAgent;

impl Agent for FailingAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        _emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        Err(AgentError::with_code("model exploded", "MODEL_ERROR"))
    }
}

struct MisbehavingAgent;

impl Agent for MisbehavingAgent {
    async fn run(
        &self,
        _input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        // Emit CONTENT without prior START — verifier should kill this
        emitter
            .emit(TextMessageContentEvent {
                base: BaseEvent::default(),
                message_id: "ghost".into(),
                delta: "x".into(),
            })
            .await?;
        Ok(RunOutcome::success())
    }
}

fn input() -> RunAgentInput {
    serde_json::from_value(serde_json::json!({ "threadId": "t1", "runId": "r1" })).unwrap()
}

#[tokio::test]
async fn run_is_framed_with_started_and_finished() {
    let events: Vec<Event> = run_agent(Arc::new(HelloAgent), input()).collect().await;
    assert!(matches!(
        &events[0],
        Event::RunStarted(e) if e.thread_id == "t1" && e.run_id == "r1"
    ));
    assert!(matches!(
        events.last().unwrap(),
        Event::RunFinished(e) if e.outcome == Some(RunFinishedOutcome::Success)
    ));
    assert_eq!(events.len(), 5); // started, msg start/content/end, finished
}

#[tokio::test]
async fn agent_error_becomes_run_error_event() {
    let events: Vec<Event> = run_agent(Arc::new(FailingAgent), input()).collect().await;
    assert!(matches!(
        events.last().unwrap(),
        Event::RunError(e) if e.message == "model exploded" && e.code.as_deref() == Some("MODEL_ERROR")
    ));
}

#[tokio::test]
async fn protocol_violation_truncates_stream_with_run_error() {
    let events: Vec<Event> = run_agent(Arc::new(MisbehavingAgent), input())
        .collect()
        .await;
    assert!(matches!(
        events.last().unwrap(),
        Event::RunError(e) if e.code.as_deref() == Some("AGUI_PROTOCOL_VIOLATION")
    ));
}

#[tokio::test]
async fn interrupt_outcome_reaches_run_finished() {
    struct InterruptingAgent;
    impl Agent for InterruptingAgent {
        async fn run(&self, _i: RunAgentInput, _e: EventEmitter) -> Result<RunOutcome, AgentError> {
            Ok(RunOutcome::Interrupt(vec![Interrupt {
                id: "int-1".into(),
                reason: "approval".into(),
                message: None,
                tool_call_id: None,
                response_schema: None,
                expires_at: None,
                metadata: None,
            }]))
        }
    }
    let events: Vec<Event> = run_agent(Arc::new(InterruptingAgent), input())
        .collect()
        .await;
    match events.last().unwrap() {
        Event::RunFinished(e) => match &e.outcome {
            Some(RunFinishedOutcome::Interrupt { interrupts }) => {
                assert_eq!(interrupts[0].id, "int-1")
            }
            other => panic!("expected interrupt outcome, got {other:?}"),
        },
        other => panic!("expected RUN_FINISHED, got {other:?}"),
    }
}

#[tokio::test]
async fn emitter_helpers_produce_wellformed_sequences() {
    struct HelperAgent;
    impl Agent for HelperAgent {
        async fn run(
            &self,
            _i: RunAgentInput,
            emitter: EventEmitter,
        ) -> Result<RunOutcome, AgentError> {
            let msg = emitter.start_text_message().await?;
            msg.content("thinking...").await?;
            let _id = msg.message_id.clone();
            msg.end().await?;

            let call = emitter.start_tool_call("get_weather").await?;
            call.args("{\"city\":\"Taipei\"}").await?;
            let tool_call_id = call.tool_call_id.clone();
            call.end().await?;
            emitter.tool_result(&tool_call_id, "sunny").await?;

            emitter
                .state_snapshot(serde_json::json!({ "counter": 1 }))
                .await?;
            emitter
                .state_delta(ag_ui_server::diff_states(
                    &serde_json::json!({ "counter": 1 }),
                    &serde_json::json!({ "counter": 2 }),
                ))
                .await?;

            emitter.messages_snapshot(vec![]).await?;
            emitter.custom("ping", serde_json::Value::Null).await?;
            emitter.step_started("plan").await?;
            emitter.step_finished("plan").await?;

            Ok(RunOutcome::success())
        }
    }

    let events: Vec<Event> = run_agent(Arc::new(HelperAgent), input()).collect().await;
    // The verifier is in the pipeline: a well-formed helper sequence must
    // reach RUN_FINISHED (not be truncated by RUN_ERROR).
    assert!(matches!(events.last().unwrap(), Event::RunFinished(_)));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::ToolCallResult(r) if r.content == "sunny"))
    );
    assert!(events.iter().any(|e| matches!(e, Event::StateDelta(d)
        if d.delta == vec![serde_json::json!({ "op": "replace", "path": "/counter", "value": 2 })])));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Custom(c) if c.name == "ping"))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::StepStarted(s) if s.step_name == "plan"))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::StepFinished(s) if s.step_name == "plan"))
    );
}

#[tokio::test]
async fn send_text_emits_complete_triple() {
    struct SendTextAgent;
    impl Agent for SendTextAgent {
        async fn run(
            &self,
            _i: RunAgentInput,
            emitter: EventEmitter,
        ) -> Result<RunOutcome, AgentError> {
            emitter.send_text("Hello, world!").await?;
            Ok(RunOutcome::success())
        }
    }

    let events: Vec<Event> = run_agent(Arc::new(SendTextAgent), input()).collect().await;
    assert!(matches!(events.last().unwrap(), Event::RunFinished(_)));
    // Should have: RUN_STARTED, TEXT_MESSAGE_START, TEXT_MESSAGE_CONTENT, TEXT_MESSAGE_END, RUN_FINISHED
    assert_eq!(events.len(), 5);
    assert!(matches!(&events[1], Event::TextMessageStart(_)));
    assert!(matches!(&events[2], Event::TextMessageContent(e) if e.delta == "Hello, world!"));
    assert!(matches!(&events[3], Event::TextMessageEnd(_)));
}
