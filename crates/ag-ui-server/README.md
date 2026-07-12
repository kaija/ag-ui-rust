# ag-ui-server

Server-side runtime for the [AG-UI (Agent-User Interaction) protocol](https://docs.ag-ui.com) in Rust.

Implement the `Agent` trait, and this crate handles lifecycle framing, protocol verification, SSE encoding, and (optionally) Axum routing. You focus on your agent logic; the runtime ensures every stream is spec-compliant.

## Features

- **`Agent` trait** — implement one async method to handle a run
- **Automatic lifecycle framing** — `RUN_STARTED`, `RUN_FINISHED`, and `RUN_ERROR` are emitted by the pipeline, not by you
- **Protocol verification** — an `EventVerifier` catches ordering violations before they reach the client
- **Typed emitter handles** — `TextMessageHandle` and `ToolCallHandle` guide you through multi-event sequences with compile-time safety
- **State diffing** — `diff_states()` computes RFC 6902 JSON Patches for `STATE_DELTA` events
- **Axum integration** (opt-in) — mount your agent as an SSE endpoint with one function call
- Built on `tokio` + `futures-util` for async streaming

## Usage

Add to your `Cargo.toml`:

```toml
[dependencies]
ag-ui-server = { version = "0.1", features = ["axum"] }
```

### Minimal agent

```rust
use ag_ui_server::protocol::{Message, RunAgentInput, UserContent};
use ag_ui_server::{Agent, AgentError, EventEmitter, RunOutcome};

struct EchoAgent;

impl Agent for EchoAgent {
    async fn run(
        &self,
        input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        // Extract the latest user message
        let text = input.messages.iter().rev().find_map(|m| match m {
            Message::User(u) => match &u.content {
                UserContent::Text(t) => Some(t.clone()),
                _ => None,
            },
            _ => None,
        }).unwrap_or_else(|| "nothing".into());

        // Stream a reply word by word
        let msg = emitter.start_text_message().await?;
        for word in format!("You said: {text}").split_inclusive(' ') {
            msg.content(word).await?;
        }
        msg.end().await?;

        Ok(RunOutcome::success())
    }
}
```

### Mount with Axum

```rust
use ag_ui_server::axum::agent_router;

#[tokio::main]
async fn main() {
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8000").await.unwrap();
    println!("AG-UI agent listening on http://0.0.0.0:8000");
    axum::serve(listener, agent_router(EchoAgent)).await.unwrap();
}
```

### Use without Axum

If you use a different HTTP framework, call `run_agent` directly to get a `Stream<Item = Event>` and encode it yourself:

```rust
use std::sync::Arc;
use ag_ui_server::pipeline::run_agent;
use ag_ui_server::encoder::EventEncoder;
use futures_util::StreamExt;

let stream = run_agent(Arc::new(EchoAgent), input);
let encoder = EventEncoder::new(None);

// Each item is an SSE frame: "data: {json}\n\n"
let mut sse_stream = stream.map(|event| encoder.encode(&event));
```

## Feature Flags

| Flag | Default | Description |
|------|---------|-------------|
| `axum` | off | Enables `agent_router()` and Axum route helpers |

## Architecture

```
Client POST /
    |
    v
[Axum handler] -- deserializes RunAgentInput
    |
    v
[run_agent pipeline]
    |-- emits RUN_STARTED
    |-- calls Agent::run(input, emitter)
    |   |-- your code emits events via EventEmitter
    |-- emits RUN_FINISHED or RUN_ERROR
    |
    v
[EventVerifier] -- validates ordering, terminates on violation
    |
    v
SSE stream --> Client
```

## License

MIT
