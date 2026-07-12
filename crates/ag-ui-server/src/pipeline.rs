//! Wires an [`Agent`] into a framed, verified event stream.

use std::future;
use std::sync::Arc;

use futures_util::{Stream, StreamExt};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use ag_ui_protocol::{
    BaseEvent, Event, RunAgentInput, RunErrorEvent, RunFinishedEvent, RunFinishedOutcome,
    RunStartedEvent,
};

use crate::agent::{Agent, RunOutcome};
use crate::emitter::EventEmitter;
use crate::verify::EventVerifier;

/// Error code attached to `RUN_ERROR` events produced by the verifier.
pub const PROTOCOL_VIOLATION_CODE: &str = "AGUI_PROTOCOL_VIOLATION";

/// Run `agent` for `input`, producing the complete framed event stream:
/// `RUN_STARTED`, the agent's events, then `RUN_FINISHED` or `RUN_ERROR`.
///
/// Every event passes through [`EventVerifier`]; a protocol violation
/// replaces the offending event with a terminal `RUN_ERROR`.
///
/// Must be called within a tokio runtime (the agent runs on a spawned task).
pub fn run_agent<A: Agent>(
    agent: Arc<A>,
    input: RunAgentInput,
) -> impl Stream<Item = Event> + Send + 'static {
    let (tx, rx) = mpsc::channel::<Event>(64);

    tokio::spawn(async move {
        let emitter = EventEmitter::new(tx);
        let thread_id = input.thread_id.clone();
        let run_id = input.run_id.clone();

        let started = RunStartedEvent {
            base: BaseEvent::default(),
            thread_id: thread_id.clone(),
            run_id: run_id.clone(),
            parent_run_id: input.parent_run_id.clone(),
            input: None,
        };
        if emitter.emit(started).await.is_err() {
            return; // client gone before we started
        }

        match agent.run(input, emitter.clone()).await {
            Ok(outcome) => {
                let (result, outcome) = match outcome {
                    RunOutcome::Success { result } => (result, RunFinishedOutcome::Success),
                    RunOutcome::Interrupt(interrupts) => {
                        (None, RunFinishedOutcome::Interrupt { interrupts })
                    }
                };
                let _ = emitter
                    .emit(RunFinishedEvent {
                        base: BaseEvent::default(),
                        thread_id,
                        run_id,
                        result,
                        outcome: Some(outcome),
                    })
                    .await;
            }
            Err(err) => {
                let code = err.code();
                let _ = emitter
                    .emit(RunErrorEvent {
                        base: BaseEvent::default(),
                        message: err.to_string(),
                        code,
                    })
                    .await;
            }
        }
    });

    verified(ReceiverStream::new(rx))
}

/// Wrap a stream with protocol-ordering verification.
fn verified(
    stream: impl Stream<Item = Event> + Send + 'static,
) -> impl Stream<Item = Event> + Send + 'static {
    stream.scan(
        (EventVerifier::default(), false),
        |(verifier, dead), event| {
            if *dead {
                return future::ready(None);
            }
            let out = match verifier.check(&event) {
                Ok(()) => event,
                Err(err) => {
                    *dead = true;
                    Event::RunError(RunErrorEvent {
                        base: BaseEvent::default(),
                        message: err.to_string(),
                        code: Some(PROTOCOL_VIOLATION_CODE.into()),
                    })
                }
            };
            future::ready(Some(out))
        },
    )
}
