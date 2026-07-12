//! Channel handle agents write protocol events to.

use ag_ui_protocol::{
    BaseEvent, CustomEvent, Event, Message, MessagesSnapshotEvent, StateDeltaEvent,
    StateSnapshotEvent, StepFinishedEvent, StepStartedEvent, TextMessageContentEvent,
    TextMessageEndEvent, TextMessageRole, TextMessageStartEvent, ToolCallArgsEvent,
    ToolCallEndEvent, ToolCallResultEvent, ToolCallStartEvent, ToolResultRole,
};
use serde_json::Value;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::error::AgentError;

/// Sends events into the run's outgoing stream.
#[derive(Clone)]
pub struct EventEmitter {
    tx: mpsc::Sender<Event>,
}

impl EventEmitter {
    #[allow(dead_code)] // used by pipeline module (task 8.3)
    pub(crate) fn new(tx: mpsc::Sender<Event>) -> Self {
        Self { tx }
    }

    /// Emit one event. Fails with [`AgentError::ClientDisconnected`] once the
    /// consumer has dropped the stream.
    pub async fn emit(&self, event: impl Into<Event>) -> Result<(), AgentError> {
        self.tx
            .send(event.into())
            .await
            .map_err(|_| AgentError::ClientDisconnected)
    }

    /// Emit a complete assistant text message; returns its generated id.
    pub async fn send_text(&self, text: impl Into<String>) -> Result<String, AgentError> {
        let msg = self.start_text_message().await?;
        msg.content(text).await?;
        let id = msg.message_id.clone();
        msg.end().await?;
        Ok(id)
    }

    /// Begin a streamed assistant text message.
    pub async fn start_text_message(&self) -> Result<TextMessageHandle, AgentError> {
        let message_id = Uuid::new_v4().to_string();
        self.emit(TextMessageStartEvent {
            base: BaseEvent::default(),
            message_id: message_id.clone(),
            role: TextMessageRole::Assistant,
            name: None,
        })
        .await?;
        Ok(TextMessageHandle {
            emitter: self.clone(),
            message_id,
        })
    }

    /// Begin a streamed tool call.
    pub async fn start_tool_call(
        &self,
        name: impl Into<String>,
    ) -> Result<ToolCallHandle, AgentError> {
        let tool_call_id = Uuid::new_v4().to_string();
        self.emit(ToolCallStartEvent {
            base: BaseEvent::default(),
            tool_call_id: tool_call_id.clone(),
            tool_call_name: name.into(),
            parent_message_id: None,
        })
        .await?;
        Ok(ToolCallHandle {
            emitter: self.clone(),
            tool_call_id,
        })
    }

    /// Emit a tool result message for a completed tool call; returns the message id.
    pub async fn tool_result(
        &self,
        tool_call_id: impl Into<String>,
        content: impl Into<String>,
    ) -> Result<String, AgentError> {
        let message_id = Uuid::new_v4().to_string();
        self.emit(ToolCallResultEvent {
            base: BaseEvent::default(),
            message_id: message_id.clone(),
            tool_call_id: tool_call_id.into(),
            content: content.into(),
            role: Some(ToolResultRole::Tool),
        })
        .await?;
        Ok(message_id)
    }

    /// Replace the shared state entirely.
    pub async fn state_snapshot(&self, snapshot: Value) -> Result<(), AgentError> {
        self.emit(StateSnapshotEvent {
            base: BaseEvent::default(),
            snapshot,
        })
        .await
    }

    /// Apply an RFC 6902 patch to the shared state (see [`crate::diff_states`]).
    pub async fn state_delta(&self, delta: Vec<Value>) -> Result<(), AgentError> {
        self.emit(StateDeltaEvent {
            base: BaseEvent::default(),
            delta,
        })
        .await
    }

    /// Replace the conversation history.
    pub async fn messages_snapshot(&self, messages: Vec<Message>) -> Result<(), AgentError> {
        self.emit(MessagesSnapshotEvent {
            base: BaseEvent::default(),
            messages,
        })
        .await
    }

    /// Emit an application-defined custom event.
    pub async fn custom(&self, name: impl Into<String>, value: Value) -> Result<(), AgentError> {
        self.emit(CustomEvent {
            base: BaseEvent::default(),
            name: name.into(),
            value,
        })
        .await
    }

    /// Mark a named step as started.
    pub async fn step_started(&self, name: impl Into<String>) -> Result<(), AgentError> {
        self.emit(StepStartedEvent {
            base: BaseEvent::default(),
            step_name: name.into(),
        })
        .await
    }

    /// Mark a named step as finished.
    pub async fn step_finished(&self, name: impl Into<String>) -> Result<(), AgentError> {
        self.emit(StepFinishedEvent {
            base: BaseEvent::default(),
            step_name: name.into(),
        })
        .await
    }
}

/// In-progress streamed text message.
pub struct TextMessageHandle {
    emitter: EventEmitter,
    /// The generated message id (share it with related events).
    pub message_id: String,
}

impl TextMessageHandle {
    /// Append a content delta.
    pub async fn content(&self, delta: impl Into<String>) -> Result<(), AgentError> {
        self.emitter
            .emit(TextMessageContentEvent {
                base: BaseEvent::default(),
                message_id: self.message_id.clone(),
                delta: delta.into(),
            })
            .await
    }

    /// Finish the message.
    pub async fn end(self) -> Result<(), AgentError> {
        self.emitter
            .emit(TextMessageEndEvent {
                base: BaseEvent::default(),
                message_id: self.message_id,
            })
            .await
    }
}

/// In-progress streamed tool call.
pub struct ToolCallHandle {
    emitter: EventEmitter,
    /// The generated tool call id (needed for `tool_result`).
    pub tool_call_id: String,
}

impl ToolCallHandle {
    /// Append an arguments delta (stringified JSON fragment).
    pub async fn args(&self, delta: impl Into<String>) -> Result<(), AgentError> {
        self.emitter
            .emit(ToolCallArgsEvent {
                base: BaseEvent::default(),
                tool_call_id: self.tool_call_id.clone(),
                delta: delta.into(),
            })
            .await
    }

    /// Finish the tool call.
    pub async fn end(self) -> Result<(), AgentError> {
        self.emitter
            .emit(ToolCallEndEvent {
                base: BaseEvent::default(),
                tool_call_id: self.tool_call_id,
            })
            .await
    }
}
