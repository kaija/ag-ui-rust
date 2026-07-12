//! Validates that an event sequence obeys the AG-UI protocol ordering rules.
//!
//! Direct port of the reference implementation in the TypeScript client
//! (`packages/client/src/verify/verify.ts`).

use std::collections::HashSet;

use ag_ui_protocol::Event;

/// A protocol-ordering violation.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub struct VerifyError(pub String);

/// Stateful checker for one event stream (supports sequential runs).
#[derive(Debug, Default)]
pub struct EventVerifier {
    active_messages: HashSet<String>,
    active_tool_calls: HashSet<String>,
    active_steps: HashSet<String>,
    thinking: bool,
    thinking_message: bool,
    first_seen: bool,
    run_started: bool,
    run_finished: bool,
    run_error: bool,
}

impl EventVerifier {
    /// Check the next event; mutates internal state on success.
    pub fn check(&mut self, event: &Event) -> Result<(), VerifyError> {
        let fail = |msg: String| Err(VerifyError(msg));

        if self.run_error {
            return fail(
                "run has already errored with RUN_ERROR; no further events allowed".into(),
            );
        }
        if self.run_finished && !matches!(event, Event::RunError(_) | Event::RunStarted(_)) {
            return fail(
                "run already finished with RUN_FINISHED; only RUN_STARTED or RUN_ERROR may follow"
                    .into(),
            );
        }
        if !self.first_seen {
            self.first_seen = true;
            if !matches!(event, Event::RunStarted(_) | Event::RunError(_)) {
                return fail("first event must be RUN_STARTED".into());
            }
        } else if matches!(event, Event::RunStarted(_)) {
            if self.run_started && !self.run_finished {
                return fail(
                    "RUN_STARTED while a run is still active; finish it with RUN_FINISHED first"
                        .into(),
                );
            }
            if self.run_finished {
                // New sequential run: reset per-run state.
                *self = EventVerifier {
                    first_seen: true,
                    ..Default::default()
                };
            }
        }

        match event {
            Event::RunStarted(_) => {
                self.run_started = true;
            }
            Event::RunFinished(_) => {
                if !self.active_steps.is_empty() {
                    return fail(format!(
                        "RUN_FINISHED with active steps: {:?}",
                        self.active_steps
                    ));
                }
                if !self.active_messages.is_empty() {
                    return fail(format!(
                        "RUN_FINISHED with active text messages: {:?}",
                        self.active_messages
                    ));
                }
                if !self.active_tool_calls.is_empty() {
                    return fail(format!(
                        "RUN_FINISHED with active tool calls: {:?}",
                        self.active_tool_calls
                    ));
                }
                self.run_finished = true;
            }
            Event::RunError(_) => {
                self.run_error = true;
            }
            Event::TextMessageStart(e) => {
                if !self.active_messages.insert(e.message_id.clone()) {
                    return fail(format!(
                        "TEXT_MESSAGE_START: message '{}' already in progress",
                        e.message_id
                    ));
                }
            }
            Event::TextMessageContent(e) => {
                if !self.active_messages.contains(&e.message_id) {
                    return fail(format!(
                        "TEXT_MESSAGE_CONTENT: no active message '{}'",
                        e.message_id
                    ));
                }
            }
            Event::TextMessageEnd(e) => {
                if !self.active_messages.remove(&e.message_id) {
                    return fail(format!(
                        "TEXT_MESSAGE_END: no active message '{}'",
                        e.message_id
                    ));
                }
            }
            Event::ToolCallStart(e) => {
                if !self.active_tool_calls.insert(e.tool_call_id.clone()) {
                    return fail(format!(
                        "TOOL_CALL_START: tool call '{}' already in progress",
                        e.tool_call_id
                    ));
                }
            }
            Event::ToolCallArgs(e) => {
                if !self.active_tool_calls.contains(&e.tool_call_id) {
                    return fail(format!(
                        "TOOL_CALL_ARGS: no active tool call '{}'",
                        e.tool_call_id
                    ));
                }
            }
            Event::ToolCallEnd(e) => {
                if !self.active_tool_calls.remove(&e.tool_call_id) {
                    return fail(format!(
                        "TOOL_CALL_END: no active tool call '{}'",
                        e.tool_call_id
                    ));
                }
            }
            Event::StepStarted(e) => {
                if !self.active_steps.insert(e.step_name.clone()) {
                    return fail(format!(
                        "STEP_STARTED: step '{}' already active",
                        e.step_name
                    ));
                }
            }
            Event::StepFinished(e) => {
                if !self.active_steps.remove(&e.step_name) {
                    return fail(format!(
                        "STEP_FINISHED: step '{}' was not started",
                        e.step_name
                    ));
                }
            }
            Event::ThinkingStart(_) => {
                if self.thinking {
                    return fail("THINKING_START: a thinking step is already in progress".into());
                }
                self.thinking = true;
            }
            Event::ThinkingEnd(_) => {
                if !self.thinking {
                    return fail("THINKING_END: no active thinking step".into());
                }
                self.thinking = false;
            }
            Event::ThinkingTextMessageStart(_) => {
                if !self.thinking {
                    return fail("THINKING_TEXT_MESSAGE_START: no active thinking step".into());
                }
                if self.thinking_message {
                    return fail(
                        "THINKING_TEXT_MESSAGE_START: a thinking message is already in progress"
                            .into(),
                    );
                }
                self.thinking_message = true;
            }
            Event::ThinkingTextMessageContent(_) => {
                if !self.thinking_message {
                    return fail(
                        "THINKING_TEXT_MESSAGE_CONTENT: no active thinking message".into(),
                    );
                }
            }
            Event::ThinkingTextMessageEnd(_) => {
                if !self.thinking_message {
                    return fail("THINKING_TEXT_MESSAGE_END: no active thinking message".into());
                }
                self.thinking_message = false;
            }
            // Chunks, state, activity, reasoning, raw, custom: allowed anywhere in a run.
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ag_ui_protocol::*;

    fn run_started() -> Event {
        Event::RunStarted(RunStartedEvent {
            base: BaseEvent::default(),
            thread_id: "t".into(),
            run_id: "r".into(),
            parent_run_id: None,
            input: None,
        })
    }

    fn run_finished() -> Event {
        Event::RunFinished(RunFinishedEvent {
            base: BaseEvent::default(),
            thread_id: "t".into(),
            run_id: "r".into(),
            result: None,
            outcome: None,
        })
    }

    fn text_start(id: &str) -> Event {
        Event::TextMessageStart(TextMessageStartEvent {
            base: BaseEvent::default(),
            message_id: id.into(),
            role: TextMessageRole::Assistant,
            name: None,
        })
    }

    fn text_end(id: &str) -> Event {
        Event::TextMessageEnd(TextMessageEndEvent {
            base: BaseEvent::default(),
            message_id: id.into(),
        })
    }

    #[test]
    fn happy_path_sequence_passes() {
        let mut v = EventVerifier::default();
        for e in [
            run_started(),
            text_start("m1"),
            text_end("m1"),
            run_finished(),
        ] {
            v.check(&e).unwrap();
        }
    }

    #[test]
    fn first_event_must_be_run_started() {
        let mut v = EventVerifier::default();
        assert!(v.check(&text_start("m1")).is_err());
    }

    #[test]
    fn content_without_start_fails() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        let content = Event::TextMessageContent(TextMessageContentEvent {
            base: BaseEvent::default(),
            message_id: "ghost".into(),
            delta: "x".into(),
        });
        assert!(v.check(&content).is_err());
    }

    #[test]
    fn finish_with_open_message_fails() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        v.check(&text_start("m1")).unwrap();
        assert!(v.check(&run_finished()).is_err());
    }

    #[test]
    fn sequential_runs_reset_state() {
        let mut v = EventVerifier::default();
        for e in [
            run_started(),
            run_finished(),
            run_started(),
            text_start("m1"),
            text_end("m1"),
            run_finished(),
        ] {
            v.check(&e).unwrap();
        }
    }

    #[test]
    fn no_events_after_run_error() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        v.check(&Event::RunError(RunErrorEvent {
            base: BaseEvent::default(),
            message: "boom".into(),
            code: None,
        }))
        .unwrap();
        assert!(v.check(&run_finished()).is_err());
    }

    #[test]
    fn run_started_during_active_run_fails() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        assert!(v.check(&run_started()).is_err());
    }

    #[test]
    fn thinking_end_without_start_fails() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        assert!(
            v.check(&Event::ThinkingEnd(ThinkingEndEvent {
                base: BaseEvent::default(),
            }))
            .is_err()
        );
    }

    #[test]
    fn thinking_double_start_fails() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        v.check(&Event::ThinkingStart(ThinkingStartEvent {
            base: BaseEvent::default(),
            title: None,
        }))
        .unwrap();
        assert!(
            v.check(&Event::ThinkingStart(ThinkingStartEvent {
                base: BaseEvent::default(),
                title: None,
            }))
            .is_err()
        );
    }

    #[test]
    fn thinking_text_message_requires_thinking_active() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        assert!(
            v.check(&Event::ThinkingTextMessageStart(
                ThinkingTextMessageStartEvent {
                    base: BaseEvent::default(),
                }
            ))
            .is_err()
        );
    }

    #[test]
    fn tool_call_lifecycle() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        v.check(&Event::ToolCallStart(ToolCallStartEvent {
            base: BaseEvent::default(),
            tool_call_id: "tc1".into(),
            tool_call_name: "search".into(),
            parent_message_id: None,
        }))
        .unwrap();
        v.check(&Event::ToolCallArgs(ToolCallArgsEvent {
            base: BaseEvent::default(),
            tool_call_id: "tc1".into(),
            delta: r#"{"q":"hi"}"#.into(),
        }))
        .unwrap();
        v.check(&Event::ToolCallEnd(ToolCallEndEvent {
            base: BaseEvent::default(),
            tool_call_id: "tc1".into(),
        }))
        .unwrap();
        v.check(&run_finished()).unwrap();
    }

    #[test]
    fn step_lifecycle() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        v.check(&Event::StepStarted(StepStartedEvent {
            base: BaseEvent::default(),
            step_name: "plan".into(),
        }))
        .unwrap();
        v.check(&Event::StepFinished(StepFinishedEvent {
            base: BaseEvent::default(),
            step_name: "plan".into(),
        }))
        .unwrap();
        v.check(&run_finished()).unwrap();
    }

    #[test]
    fn finish_with_open_tool_call_fails() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        v.check(&Event::ToolCallStart(ToolCallStartEvent {
            base: BaseEvent::default(),
            tool_call_id: "tc1".into(),
            tool_call_name: "search".into(),
            parent_message_id: None,
        }))
        .unwrap();
        assert!(v.check(&run_finished()).is_err());
    }

    #[test]
    fn finish_with_open_step_fails() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        v.check(&Event::StepStarted(StepStartedEvent {
            base: BaseEvent::default(),
            step_name: "plan".into(),
        }))
        .unwrap();
        assert!(v.check(&run_finished()).is_err());
    }
}
