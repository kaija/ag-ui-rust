//! Errors surfaced by agent implementations and the run pipeline.

/// Error returned by [`crate::Agent::run`] or the event pipeline.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    /// The client went away; emitting further events is pointless.
    #[error("client disconnected")]
    ClientDisconnected,
    /// The agent failed; becomes a `RUN_ERROR` event on the stream.
    #[error("{message}")]
    Failed {
        message: String,
        code: Option<String>,
    },
}

impl AgentError {
    /// A failure with a message only.
    pub fn msg(message: impl Into<String>) -> Self {
        Self::Failed {
            message: message.into(),
            code: None,
        }
    }

    /// A failure with a message and a machine-readable code.
    pub fn with_code(message: impl Into<String>, code: impl Into<String>) -> Self {
        Self::Failed {
            message: message.into(),
            code: Some(code.into()),
        }
    }

    /// The machine-readable error code, if any.
    pub fn code(&self) -> Option<String> {
        match self {
            Self::Failed { code, .. } => code.clone(),
            Self::ClientDisconnected => None,
        }
    }
}
