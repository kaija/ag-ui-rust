#![cfg(feature = "axum")]

use ag_ui_protocol::*;
use ag_ui_server::axum::agent_router;
use ag_ui_server::{Agent, AgentError, EventEmitter, RunOutcome};
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

struct HelloAgent;

impl Agent for HelloAgent {
    async fn run(
        &self,
        _i: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        emitter.send_text("Hello world!").await?;
        Ok(RunOutcome::success())
    }
}

#[tokio::test]
async fn post_run_streams_sse_events() {
    let app = agent_router(HelloAgent);

    let body = serde_json::json!({
        "threadId": "t1", "runId": "r1", "state": null,
        "messages": [], "tools": [], "context": [], "forwardedProps": {}
    });
    let response = app
        .oneshot(
            Request::post("/")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "text/event-stream")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );

    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();

    // Parse every SSE data frame back into typed events.
    let events: Vec<Event> = text
        .split("\n\n")
        .filter_map(|frame| frame.strip_prefix("data:"))
        .map(|json| serde_json::from_str(json.trim()).unwrap())
        .collect();

    assert!(matches!(
        &events[0],
        Event::RunStarted(e) if e.run_id == "r1"
    ));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::TextMessageContent(c) if c.delta == "Hello world!"))
    );
    assert!(matches!(events.last().unwrap(), Event::RunFinished(_)));
}

#[tokio::test]
async fn malformed_input_is_rejected_with_4xx() {
    let app = agent_router(HelloAgent);
    let response = app
        .oneshot(
            Request::post("/")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{\"runId\": 42}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(response.status().is_client_error());
}
