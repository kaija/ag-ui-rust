//! End-to-end integration test that mimics the `@ag-ui/client` behaviour:
//! 1. Starts a real HTTP server (binds an OS-assigned port).
//! 2. Sends a POST request with a valid `RunAgentInput` JSON body.
//! 3. Reads the SSE stream chunk-by-chunk (as a real browser/client would).
//! 4. Validates the full event lifecycle: RunStarted → messages → RunFinished.

#![cfg(feature = "axum")]

use std::time::Duration;

use ag_ui_protocol::*;
use ag_ui_server::axum::agent_router;
use ag_ui_server::{Agent, AgentError, EventEmitter, RunOutcome};
use futures_util::StreamExt;
use reqwest::Client;

/// Agent that echoes back user text word-by-word (mirrors the agentic-chat example).
struct EchoAgent;

impl Agent for EchoAgent {
    async fn run(
        &self,
        input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        let user_text = input
            .messages
            .iter()
            .rev()
            .find_map(|m| match m {
                Message::User(u) => match &u.content {
                    UserContent::Text(t) => Some(t.clone()),
                    UserContent::Parts(_) => Some("(multimodal)".to_string()),
                },
                _ => None,
            })
            .unwrap_or_else(|| "nothing".to_string());

        let msg = emitter.start_text_message().await?;
        for word in format!("Echo: {user_text}").split_inclusive(' ') {
            msg.content(word).await?;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        msg.end().await?;
        Ok(RunOutcome::success())
    }
}

/// Boots the server on a random port and returns the base URL.
async fn start_server() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let url = format!("http://{addr}");
    tokio::spawn(async move {
        axum::serve(listener, agent_router(EchoAgent))
            .await
            .unwrap();
    });
    // Give the server a moment to be ready.
    tokio::time::sleep(Duration::from_millis(50)).await;
    url
}

/// Parse SSE frames from raw text into typed events.
fn parse_sse_events(raw: &str) -> Vec<Event> {
    raw.split("\n\n")
        .filter_map(|frame| frame.strip_prefix("data:"))
        .filter_map(|json| serde_json::from_str(json.trim()).ok())
        .collect()
}

#[tokio::test]
async fn full_run_lifecycle_over_http() {
    let base_url = start_server().await;
    let client = Client::new();

    let payload = serde_json::json!({
        "threadId": "thread-1",
        "runId": "run-1",
        "state": null,
        "messages": [
            {
                "id": "msg-1",
                "role": "user",
                "content": "Hello AG-UI"
            }
        ],
        "tools": [],
        "context": [],
        "forwardedProps": {}
    });

    let resp = client
        .post(&base_url)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream")
        .json(&payload)
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);
    assert!(
        resp.headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );

    // Stream the body chunk by chunk (just like the AG-UI TS client's ReadableStream).
    let mut stream = resp.bytes_stream();
    let mut full_body = String::new();
    while let Some(chunk) = stream.next().await {
        let bytes: bytes::Bytes = chunk.unwrap();
        full_body.push_str(&String::from_utf8_lossy(&bytes));
    }

    let events = parse_sse_events(&full_body);

    // Verify the event lifecycle.
    assert!(
        !events.is_empty(),
        "Expected at least one event, got none. Raw body:\n{full_body}"
    );

    // First event must be RunStarted.
    assert!(
        matches!(&events[0], Event::RunStarted(e) if e.run_id == "run-1"),
        "First event should be RunStarted, got: {:?}",
        &events[0]
    );

    // Last event must be RunFinished.
    assert!(
        matches!(events.last().unwrap(), Event::RunFinished(_)),
        "Last event should be RunFinished, got: {:?}",
        events.last().unwrap()
    );

    // Should contain message start, content, and end events.
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::TextMessageStart(_)))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::TextMessageContent(_)))
    );
    assert!(events.iter().any(|e| matches!(e, Event::TextMessageEnd(_))));

    // Reconstruct the message text from content deltas.
    let full_text: String = events
        .iter()
        .filter_map(|e| match e {
            Event::TextMessageContent(c) => Some(c.delta.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(full_text, "Echo: Hello AG-UI");
}

#[tokio::test]
async fn client_receives_proper_error_on_bad_payload() {
    let base_url = start_server().await;
    let client = Client::new();

    // Send invalid JSON (missing required fields).
    let resp = client
        .post(&base_url)
        .header("Content-Type", "application/json")
        .body(r#"{"runId": 42}"#)
        .send()
        .await
        .unwrap();

    // Should get a 4xx error, just like the TS client expects.
    assert!(
        resp.status().is_client_error(),
        "Expected 4xx, got {}",
        resp.status()
    );
}

#[tokio::test]
async fn multiple_messages_echo_last_user_message() {
    let base_url = start_server().await;
    let client = Client::new();

    let payload = serde_json::json!({
        "threadId": "thread-2",
        "runId": "run-2",
        "state": null,
        "messages": [
            { "id": "msg-1", "role": "user", "content": "First message" },
            { "id": "msg-2", "role": "assistant", "content": "I replied" },
            { "id": "msg-3", "role": "user", "content": "Second message" }
        ],
        "tools": [],
        "context": [],
        "forwardedProps": {}
    });

    let resp = client
        .post(&base_url)
        .header("Content-Type", "application/json")
        .header("Accept", "text/event-stream")
        .json(&payload)
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body = resp.text().await.unwrap();
    let events = parse_sse_events(&body);

    // Should echo the LAST user message.
    let full_text: String = events
        .iter()
        .filter_map(|e| match e {
            Event::TextMessageContent(c) => Some(c.delta.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(full_text, "Echo: Second message");
}

#[tokio::test]
async fn concurrent_requests_are_independent() {
    let base_url = start_server().await;
    let client = Client::new();

    let make_request = |run_id: String, text: String| {
        let client = client.clone();
        let url = base_url.clone();
        async move {
            let payload = serde_json::json!({
                "threadId": "t",
                "runId": run_id,
                "state": null,
                "messages": [{ "id": "m", "role": "user", "content": text }],
                "tools": [],
                "context": [],
                "forwardedProps": {}
            });
            let resp = client
                .post(&url)
                .header("Content-Type", "application/json")
                .json(&payload)
                .send()
                .await
                .unwrap();
            resp.text().await.unwrap()
        }
    };

    // Fire two concurrent requests.
    let (body1, body2) = tokio::join!(
        make_request("r1".to_string(), "alpha".to_string()),
        make_request("r2".to_string(), "beta".to_string())
    );

    let events1 = parse_sse_events(&body1);
    let events2 = parse_sse_events(&body2);

    let text1: String = events1
        .iter()
        .filter_map(|e| match e {
            Event::TextMessageContent(c) => Some(c.delta.as_str()),
            _ => None,
        })
        .collect();
    let text2: String = events2
        .iter()
        .filter_map(|e| match e {
            Event::TextMessageContent(c) => Some(c.delta.as_str()),
            _ => None,
        })
        .collect();

    assert_eq!(text1, "Echo: alpha");
    assert_eq!(text2, "Echo: beta");
}
