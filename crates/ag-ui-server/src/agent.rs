//! The trait agent authors implement.

use std::future::Future;

use serde_json::Value;

use ag_ui_protocol::capabilities::AgentCapabilities;
use ag_ui_protocol::{Interrupt, RunAgentInput};

use crate::emitter::EventEmitter;
use crate::error::AgentError;

/// How a successful run ended.
#[derive(Debug, Clone, PartialEq)]
pub enum RunOutcome {
    /// Normal completion, with an optional structured result.
    Success { result: Option<Value> },
    /// Pause on one or more interrupts; the client resumes via `RunAgentInput.resume`.
    Interrupt(Vec<Interrupt>),
}

impl RunOutcome {
    /// Normal completion with no result payload.
    pub fn success() -> Self {
        RunOutcome::Success { result: None }
    }

    /// Normal completion with a structured result.
    pub fn with_result(result: Value) -> Self {
        RunOutcome::Success {
            result: Some(result),
        }
    }
}

/// An AG-UI agent. Implement `run` to stream events for one run.
///
/// The pipeline emits `RUN_STARTED` before calling `run` and `RUN_FINISHED`
/// (from the returned [`RunOutcome`]) or `RUN_ERROR` (from the returned error)
/// after — implementations must not emit those lifecycle events themselves.
pub trait Agent: Send + Sync + 'static {
    /// Handle one run: read `input`, stream events through `emitter`.
    fn run(
        &self,
        input: RunAgentInput,
        emitter: EventEmitter,
    ) -> impl Future<Output = Result<RunOutcome, AgentError>> + Send;

    /// Optional capability descriptor for discovery UIs.
    fn capabilities(&self) -> Option<AgentCapabilities> {
        None
    }
}
