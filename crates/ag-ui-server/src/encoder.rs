//! Encodes protocol events for transport.

use ag_ui_protocol::Event;

/// Content type for SSE streams.
pub const SSE_CONTENT_TYPE: &str = "text/event-stream";

/// AG-UI protocol media type (reserved for future content negotiation).
pub const AGUI_PROTO_MEDIA_TYPE: &str = "application/x-ag-ui";

/// Encodes [`Event`]s as Server-Sent Events (SSE) frames.
pub struct EventEncoder;

impl EventEncoder {
    /// Create a new encoder. The `accept` header is reserved for future
    /// content-type negotiation (e.g., protobuf); today only SSE is supported.
    pub fn new(_accept: Option<&str>) -> Self {
        Self
    }

    /// The HTTP content type to use for the response.
    pub fn content_type(&self) -> &'static str {
        SSE_CONTENT_TYPE
    }

    /// Encode a single event as an SSE `data:` frame.
    ///
    /// Output format: `data: {compact_json}\n\n`
    pub fn encode(&self, event: &Event) -> String {
        let json = serde_json::to_string(event).expect("Event serialization should not fail");
        format!("data: {json}\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ag_ui_protocol::{
        BaseEvent, Event, RunErrorEvent, RunStartedEvent, TextMessageContentEvent,
    };

    #[test]
    fn encodes_sse_frame_exactly_like_reference_sdks() {
        let encoder = EventEncoder::new(Some("text/event-stream"));
        let event = Event::RunError(RunErrorEvent {
            base: BaseEvent::default(),
            message: "boom".into(),
            code: None,
        });
        assert_eq!(encoder.content_type(), "text/event-stream");
        assert_eq!(
            encoder.encode(&event),
            "data: {\"type\":\"RUN_ERROR\",\"message\":\"boom\"}\n\n"
        );
    }

    #[test]
    fn content_type_is_text_event_stream() {
        let encoder = EventEncoder::new(None);
        assert_eq!(encoder.content_type(), "text/event-stream");
    }

    #[test]
    fn json_is_compact_no_pretty_printing() {
        let encoder = EventEncoder::new(None);
        let event = Event::RunStarted(RunStartedEvent {
            base: BaseEvent::default(),
            thread_id: "t1".into(),
            run_id: "r1".into(),
            parent_run_id: None,
            input: None,
        });
        let frame = encoder.encode(&event);
        // Should NOT contain newlines within the JSON portion
        let json_part = frame
            .strip_prefix("data: ")
            .unwrap()
            .strip_suffix("\n\n")
            .unwrap();
        assert!(
            !json_part.contains('\n'),
            "JSON should be compact: {json_part}"
        );
        assert!(
            !json_part.contains("  "),
            "JSON should not be indented: {json_part}"
        );
    }

    #[test]
    fn frame_format_data_prefix_and_double_newline() {
        let encoder = EventEncoder::new(None);
        let event = Event::TextMessageContent(TextMessageContentEvent {
            base: BaseEvent::default(),
            message_id: "m1".into(),
            delta: "hello".into(),
        });
        let frame = encoder.encode(&event);
        assert!(
            frame.starts_with("data: "),
            "frame must start with 'data: '"
        );
        assert!(
            frame.ends_with("\n\n"),
            "frame must end with double newline"
        );
    }
}
