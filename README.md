# ag-ui-rust

A Rust implementation of the [AG-UI (Agent-User Interaction) protocol](https://docs.ag-ui.com) — the open, event-based protocol for streaming structured events between AI agents and frontend applications.

🌐 [ag-ui-rust.arlo-ai.app](https://ag-ui-rust.arlo-ai.app)

## Crates

| Crate | Description |
|-------|-------------|
| [`ag-ui-protocol`](crates/ag-ui-protocol/) | Wire-compatible data types for all 33 AG-UI events, messages, capabilities, and input payloads. Zero runtime deps. |
| [`ag-ui-server`](crates/ag-ui-server/) | Server runtime: `Agent` trait, lifecycle pipeline, protocol verification, SSE encoding, and optional Axum integration. |

## Quick Start

```toml
[dependencies]
ag-ui-server = { version = "0.1", features = ["axum"] }
```

```rust
use ag_ui_server::axum::agent_router;
use ag_ui_server::protocol::{Message, RunAgentInput, UserContent};
use ag_ui_server::{Agent, AgentError, EventEmitter, RunOutcome};

struct MyAgent;

impl Agent for MyAgent {
    async fn run(
        &self,
        input: RunAgentInput,
        emitter: EventEmitter,
    ) -> Result<RunOutcome, AgentError> {
        let msg = emitter.start_text_message().await?;
        msg.content("Hello from Rust!").await?;
        msg.end().await?;
        Ok(RunOutcome::success())
    }
}

#[tokio::main]
async fn main() {
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8000").await.unwrap();
    axum::serve(listener, agent_router(MyAgent)).await.unwrap();
}
```

## What You Get

- **Protocol fidelity** — 98% spec coverage, wire-compatible with the TypeScript and Python SDKs
- **Lifecycle framing** — `RUN_STARTED` / `RUN_FINISHED` / `RUN_ERROR` emitted automatically
- **Protocol verification** — ordering violations are caught and surfaced as `RUN_ERROR` before reaching the client
- **Typed streaming handles** — `TextMessageHandle` and `ToolCallHandle` prevent invalid event sequences at the type level
- **State management** — RFC 6902 JSON Patch diffing via `diff_states()`
- **Framework flexibility** — use the Axum integration or call `run_agent()` directly with any HTTP framework

## Project Structure

```
ag-ui-rust/
  crates/
    ag-ui-protocol/   # Pure data types (serde only)
    ag-ui-server/     # Async runtime (tokio + futures-util)
  examples/
    agentic-chat/     # Minimal working agent server
```

## Running the Example

```sh
cargo run -p agentic-chat
# Agent listening on http://0.0.0.0:8000
```

Test with curl:

```sh
curl -X POST http://localhost:8000 \
  -H "Content-Type: application/json" \
  -d '{"threadId":"t1","runId":"r1","messages":[{"role":"user","id":"m1","content":"Hi"}],"tools":[],"context":[],"state":null,"forwardedProps":{}}'
```

## Building

```sh
cargo build --workspace
cargo test --workspace
```

## License

MIT
