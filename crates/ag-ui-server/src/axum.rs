//! Axum integration: mount an [`Agent`] as an SSE endpoint.

use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::State;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::routing::post;
use axum::{Json, Router};
use futures_util::{Stream, StreamExt};

use ag_ui_protocol::RunAgentInput;

use crate::agent::Agent;
use crate::pipeline::run_agent;

/// A router exposing `agent` at `POST /` per the AG-UI HTTP contract.
///
/// Nest it wherever you like: `Router::new().nest("/my-agent", agent_router(agent))`.
pub fn agent_router<A: Agent>(agent: A) -> Router {
    Router::new()
        .route("/", post(run_handler::<A>))
        .with_state(Arc::new(agent))
}

async fn run_handler<A: Agent>(
    State(agent): State<Arc<A>>,
    Json(input): Json<RunAgentInput>,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let stream = run_agent(agent, input).map(|event| {
        let json = serde_json::to_string(&event)
            .expect("protocol events always serialize: string keys only");
        Ok(SseEvent::default().data(json))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
