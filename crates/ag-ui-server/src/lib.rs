//! Server-side runtime for the AG-UI (Agent-User Interaction) protocol.
//!
//! Provides the [`Agent`] trait, [`EventEmitter`], run pipeline with lifecycle
//! framing and protocol verification, SSE encoder, and optional Axum integration.

pub mod agent;
pub mod emitter;
pub mod encoder;
pub mod error;
pub mod verify;

pub use ag_ui_protocol as protocol;
pub use agent::{Agent, RunOutcome};
pub use emitter::{EventEmitter, TextMessageHandle, ToolCallHandle};
pub use encoder::{AGUI_PROTO_MEDIA_TYPE, EventEncoder, SSE_CONTENT_TYPE};
pub use error::AgentError;
pub use verify::{EventVerifier, VerifyError};

pub mod pipeline;
pub use pipeline::{PROTOCOL_VIOLATION_CODE, run_agent};

pub mod state;
pub use state::diff_states;

#[cfg(feature = "axum")]
pub mod axum;
