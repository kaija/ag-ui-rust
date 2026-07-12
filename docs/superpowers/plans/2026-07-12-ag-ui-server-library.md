# AG-UI Rust Server-Side Library Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rust workspace implementing the full server side of the AG-UI protocol: complete protocol types (all 33 events, all 7 message roles, interrupts, capabilities), an SSE event encoder, an event-sequence verifier, an ergonomic `Agent` trait + streaming run pipeline, and a plug-in Axum integration — wire-compatible with the official TypeScript and Python SDKs.

**Architecture:** Two library crates. `ag-ui-protocol` is a pure-data crate (serde types only, no async) defining the wire format. `ag-ui-server` builds the server runtime on top: an `Agent` trait users implement, an `EventEmitter` that agents write events to, a pipeline that frames every run with `RUN_STARTED`/`RUN_FINISHED`/`RUN_ERROR` and verifies event ordering, an SSE encoder, and a feature-gated Axum router. An example binary mirrors the official `server-starter` integration.

**Tech Stack:** Rust (edition 2024, latest stable toolchain), serde/serde_json, thiserror, tokio + tokio-stream + futures-util, uuid, json-patch, axum (optional feature), GitHub Actions CI, Docker for the example server.

## Global Constraints

- Rust edition **2024**, minimum toolchain = latest stable (1.85+). Install deps with `cargo add` (latest stable versions) — do not hand-pin versions.
- Crate names: **`ag-ui-protocol`** and **`ag-ui-server`**. (`ag-ui-core` / `ag-ui-client` are taken on crates.io by the community *client* SDK, which is missing 9 newer event types — see Research Summary.)
- **Wire compatibility is non-negotiable.** Rules (from `references/ag-ui/sdks/python/ag_ui/core/`):
  - JSON field names are **camelCase** (`threadId`, `toolCallId`, `forwardedProps`).
  - Event discriminator is a `"type"` field in **SCREAMING_SNAKE_CASE** (`"TEXT_MESSAGE_START"`).
  - Message discriminator is a `"role"` field in **lowercase** (`"assistant"`).
  - `None`/absent fields are **omitted** from serialized JSON (every `Option` field gets `#[serde(skip_serializing_if = "Option::is_none")]`), never emitted as `null`.
  - Unknown JSON fields are **ignored** on deserialization (serde default — do not add `deny_unknown_fields`).
  - SSE frame format is exactly `data: {json}\n\n`, content type `text/event-stream`.
- Every task: `cargo fmt --all` clean, `cargo clippy --workspace --all-features -- -D warnings` clean.
- All public items get a rustdoc comment (one line is fine).
- Runtime dependencies limited to: `serde`, `serde_json`, `thiserror`, `futures-util`, `tokio`, `tokio-stream`, `uuid`, `json-patch`, `axum` (behind feature). Dev-only: `tower`, `http-body-util`, `serde_json` `json!` fixtures.

---

## Research Summary (read this before Task 1)

Everything below was verified against the reference checkout at `references/ag-ui/` (protocol repo, July 2026 state).

### Ground-truth files

| What | Reference file |
|---|---|
| Event definitions (canonical, 33 events) | `references/ag-ui/sdks/python/ag_ui/core/events.py` |
| Message / input types | `references/ag-ui/sdks/python/ag_ui/core/types.py` |
| Capabilities descriptor | `references/ag-ui/sdks/python/ag_ui/core/capabilities.py` |
| SSE encoder (Python, SSE-only) | `references/ag-ui/sdks/python/ag_ui/encoder/encoder.py` |
| SSE + protobuf encoder (TS) | `references/ag-ui/sdks/typescript/packages/encoder/src/encoder.ts` |
| Event-ordering rules | `references/ag-ui/sdks/typescript/packages/client/src/verify/verify.ts` |
| Canonical server endpoint shape | `references/ag-ui/integrations/server-starter/python/examples/example_server/__init__.py` |
| Community Rust SDK (client-only) | `references/ag-ui/sdks/community/rust/` |

### How an AG-UI server works

1. Client sends `POST /` with a JSON `RunAgentInput` body (`threadId`, `runId`, `state`, `messages`, `tools`, `context`, `forwardedProps`, optional `resume`).
2. Server responds with a `text/event-stream` body; each protocol event is one SSE frame: `data: {event-json}\n\n`.
3. First event must be `RUN_STARTED`; the stream ends with `RUN_FINISHED` (success or interrupt outcome) or `RUN_ERROR`. Between them the agent streams text messages (start/content/end triples), tool calls (start/args/end + result), state snapshots/deltas (JSON Patch RFC 6902), steps, thinking/reasoning, activity, raw and custom events.
4. Sequential runs may share one stream: a new `RUN_STARTED` is allowed only after `RUN_FINISHED`.

### Gap analysis vs. the community Rust SDK

The community crates (`ag-ui-core`, `ag-ui-client`) are **client-side only** (HttpAgent, SSE parsing, subscribers) and cover only 24 of 33 events. Missing: all 7 `REASONING_*` events, `ACTIVITY_SNAPSHOT`/`ACTIVITY_DELTA`, the `RunFinished` interrupt `outcome`, `Interrupt`/`ResumeEntry`, multimodal `UserMessage` content, `activity`/`reasoning` message roles, `encryptedValue` fields, and the capabilities descriptor. There is **no server crate anywhere in the ecosystem** — that is what this project builds. We implement the current protocol in our own `ag-ui-protocol` crate rather than depending on the stale community core; contributing types upstream later is a possible follow-up, not a dependency.

### Out of scope (deliberate — do not build)

- **Protobuf binary transport** (`application/vnd.ag-ui.event+proto`, 4-byte big-endian length-prefixed frames). Optional in the ecosystem — the official Python server SDK ships SSE only. The `EventEncoder` API leaves room for it (accepts the `Accept` header). Add as a separate plan if a client actually negotiates it; proto files live at `references/ag-ui/sdks/typescript/packages/proto/src/proto/`.
- **WebSocket / webhook transports** — not part of the standard server contract.
- **Client-side features** (HttpAgent, subscribers, state application) — the community crates already do this.
- **Middleware layer** (throttling, MCP bridging) — composes on top later; the `Stream<Item = Event>` boundary is the extension point.

## Core Architecture

```
                      ag-ui-server (runtime crate)
┌─────────────────────────────────────────────────────────────────┐
│  axum feature                                                   │
│  ┌───────────────┐   POST / (Json<RunAgentInput>)               │
│  │ agent_router  │──────────────┐                               │
│  └───────────────┘              ▼                               │
│                    ┌─────────────────────────┐                  │
│   user implements  │ run_agent(agent, input) │                  │
│  ┌──────────────┐  │  1. emit RUN_STARTED    │   mpsc channel   │
│  │ trait Agent  │◄─┤  2. agent.run(..).await │◄────────────┐    │
│  │  fn run(     │  │  3. emit RUN_FINISHED   │             │    │
│  │   input,     │  │     or RUN_ERROR        │   ┌─────────┴──┐ │
│  │   emitter)   │  └───────────┬─────────────┘   │EventEmitter│ │
│  └──────────────┘              ▼                 │ .emit()    │ │
│                    ┌─────────────────────────┐   │ .send_text │ │
│                    │ EventVerifier (stream   │   │ .tool_call │ │
│                    │ adapter: ordering rules)│   │ .state_*   │ │
│                    └───────────┬─────────────┘   └────────────┘ │
│                                ▼                                │
│         Stream<Item = Event> ──► EventEncoder (SSE)             │
│                                  or axum Sse response           │
└────────────────────────────────┬────────────────────────────────┘
                                 │ depends on
                                 ▼
                      ag-ui-protocol (pure data)
        ┌──────────────────────────────────────────────┐
        │ message.rs  7 message roles, multimodal      │
        │ input.rs    RunAgentInput, Tool, Context,    │
        │             Interrupt, ResumeEntry           │
        │ events.rs   Event enum, 33 event structs     │
        │ capabilities.rs  AgentCapabilities descriptor│
        └──────────────────────────────────────────────┘
```

Data flow: HTTP request → `RunAgentInput` → `run_agent` spawns the agent onto a tokio task with an `EventEmitter` (mpsc sender) → events flow through the `EventVerifier` stream adapter (protocol violations become a terminal `RUN_ERROR`) → encoded as SSE frames → streamed to the client. The pipeline owns run framing, so an agent implementation cannot forget `RUN_STARTED`/`RUN_FINISHED` or emit them twice.

## File Structure

```
ag-ui-rust/
├── Cargo.toml                        # workspace
├── crates/
│   ├── ag-ui-protocol/
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs                # module decls + re-exports
│   │   │   ├── message.rs            # Role, Message enum, 7 message structs, multimodal content
│   │   │   ├── input.rs              # RunAgentInput, Tool, Context, Interrupt, ResumeEntry, State
│   │   │   ├── events.rs             # BaseEvent, 33 event structs, Event enum, RunFinishedOutcome
│   │   │   └── capabilities.rs       # AgentCapabilities + 11 category structs
│   │   └── tests/
│   │       └── wire.rs               # exact wire-format fixtures (cross-SDK compatibility)
│   └── ag-ui-server/
│       ├── Cargo.toml                # features: axum
│       ├── src/
│       │   ├── lib.rs                # module decls + re-exports + `pub use ag_ui_protocol as protocol`
│       │   ├── error.rs              # AgentError
│       │   ├── encoder.rs            # EventEncoder (SSE)
│       │   ├── verify.rs             # EventVerifier state machine
│       │   ├── agent.rs              # Agent trait, RunOutcome
│       │   ├── emitter.rs            # EventEmitter + TextMessageHandle + ToolCallHandle
│       │   ├── pipeline.rs           # run_agent(), verified stream adapter
│       │   ├── state.rs              # diff_states() JSON Patch helper
│       │   └── axum.rs               # agent_router() (feature = "axum")
│       └── tests/
│           ├── pipeline.rs           # end-to-end run framing tests
│           └── axum_router.rs        # HTTP → SSE integration test (feature = "axum")
├── examples/
│   └── agentic-chat/
│       ├── Cargo.toml
│       └── src/main.rs               # mirrors references server-starter
├── Dockerfile                        # example server image
├── docker-compose.yml
├── README.md
└── .github/workflows/ci.yml
```

---

### Task 1: Workspace scaffold + message types

**Files:**
- Create: `Cargo.toml` (workspace root)
- Create: `crates/ag-ui-protocol/Cargo.toml`
- Create: `crates/ag-ui-protocol/src/lib.rs`
- Create: `crates/ag-ui-protocol/src/message.rs`
- Test: `crates/ag-ui-protocol/tests/wire.rs`

**Interfaces:**
- Consumes: nothing (first task).
- Produces: `ag_ui_protocol::{Role, TextMessageRole, FunctionCall, ToolCall, ToolCallType, InputContent, InputContentSource, UserContent, Message, DeveloperMessage, SystemMessage, AssistantMessage, UserMessage, ToolMessage, ActivityMessage, ReasoningMessage}` — exact shapes below; later tasks use them verbatim.

- [ ] **Step 1: Create the workspace and crate skeleton**

Root `Cargo.toml`:

```toml
[workspace]
resolver = "3"
members = ["crates/*", "examples/*"]

[workspace.package]
edition = "2024"
license = "MIT"
repository = "https://github.com/kaija/ag-ui-rust"
```

Create the protocol crate and add deps:

```bash
mkdir -p crates/ag-ui-protocol/src crates/ag-ui-protocol/tests
cd crates/ag-ui-protocol
cargo init --lib --name ag-ui-protocol
cargo add serde --features derive
cargo add serde_json
```

Edit `crates/ag-ui-protocol/Cargo.toml` so the package section inherits the workspace:

```toml
[package]
name = "ag-ui-protocol"
version = "0.1.0"
description = "Data types for the AG-UI (Agent-User Interaction) protocol."
edition.workspace = true
license.workspace = true
repository.workspace = true
```

`crates/ag-ui-protocol/src/lib.rs`:

```rust
//! Data types for the AG-UI (Agent-User Interaction) protocol.
//!
//! Wire-compatible with the official TypeScript and Python SDKs:
//! camelCase fields, SCREAMING_SNAKE_CASE `type` discriminators on events,
//! lowercase `role` discriminators on messages, `None` fields omitted.

pub mod message;

pub use message::*;
```

Run: `cargo check -p ag-ui-protocol` → passes (empty module error until Step 3 — create an empty `src/message.rs` now to make it compile).

- [ ] **Step 2: Write the failing wire-format test**

`crates/ag-ui-protocol/tests/wire.rs`:

```rust
use ag_ui_protocol::*;
use serde_json::json;

#[test]
fn message_wire_format_matches_reference_sdks() {
    let messages: Vec<Message> = vec![
        Message::User(UserMessage {
            id: "u1".into(),
            content: UserContent::Text("hello".into()),
            name: None,
            encrypted_value: None,
        }),
        Message::Assistant(AssistantMessage {
            id: "a1".into(),
            content: Some("hi".into()),
            name: None,
            tool_calls: Some(vec![ToolCall {
                id: "tc1".into(),
                call_type: ToolCallType::Function,
                function: FunctionCall {
                    name: "get_weather".into(),
                    arguments: "{\"city\":\"Taipei\"}".into(),
                },
                encrypted_value: None,
            }]),
            encrypted_value: None,
        }),
        Message::Tool(ToolMessage {
            id: "t1".into(),
            content: "sunny".into(),
            tool_call_id: "tc1".into(),
            error: None,
            encrypted_value: None,
        }),
    ];

    let expected = json!([
        { "role": "user", "id": "u1", "content": "hello" },
        { "role": "assistant", "id": "a1", "content": "hi",
          "toolCalls": [ { "id": "tc1", "type": "function",
              "function": { "name": "get_weather", "arguments": "{\"city\":\"Taipei\"}" } } ] },
        { "role": "tool", "id": "t1", "content": "sunny", "toolCallId": "tc1" }
    ]);

    assert_eq!(serde_json::to_value(&messages).unwrap(), expected);
    // Round-trip: deserialize the canonical JSON back into typed messages.
    let parsed: Vec<Message> = serde_json::from_value(expected).unwrap();
    assert_eq!(parsed, messages);
}

#[test]
fn multimodal_user_content_round_trips() {
    let wire = json!({
        "role": "user", "id": "u2",
        "content": [
            { "type": "text", "text": "what is this?" },
            { "type": "image",
              "source": { "type": "url", "value": "https://x.test/cat.png", "mimeType": "image/png" } }
        ]
    });
    let msg: Message = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(&msg).unwrap(), wire);
}
```

- [ ] **Step 3: Run tests to verify they fail**

Run: `cargo test -p ag-ui-protocol`
Expected: FAIL — unresolved imports (`Message`, `UserMessage`, …).

- [ ] **Step 4: Implement `message.rs`**

`crates/ag-ui-protocol/src/message.rs` (complete file):

```rust
//! Message types shared between `RunAgentInput` and `MESSAGES_SNAPSHOT` events.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Role of a message author.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Developer,
    System,
    Assistant,
    User,
    Tool,
    Activity,
    Reasoning,
}

/// Roles a streamed text message may carry (any role except tool/activity/reasoning).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextMessageRole {
    Developer,
    System,
    #[default]
    Assistant,
    User,
}

/// Name and (JSON-encoded string) arguments of a function call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionCall {
    pub name: String,
    pub arguments: String,
}

/// Discriminator for [`ToolCall::call_type`]; the protocol only defines `"function"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ToolCallType {
    #[default]
    #[serde(rename = "function")]
    Function,
}

/// A tool call made by the assistant, modelled after OpenAI tool calls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type", default)]
    pub call_type: ToolCallType,
    pub function: FunctionCall,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_value: Option<String>,
}

/// Where the bytes of a multimodal content part come from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum InputContentSource {
    /// Inline base64-encoded data.
    Data { value: String, mime_type: String },
    /// URL-referenced data.
    Url {
        value: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        mime_type: Option<String>,
    },
}

/// One part of a multimodal user message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum InputContent {
    Text {
        text: String,
    },
    Image {
        source: InputContentSource,
        #[serde(skip_serializing_if = "Option::is_none")]
        metadata: Option<Value>,
    },
    Audio {
        source: InputContentSource,
        #[serde(skip_serializing_if = "Option::is_none")]
        metadata: Option<Value>,
    },
    Video {
        source: InputContentSource,
        #[serde(skip_serializing_if = "Option::is_none")]
        metadata: Option<Value>,
    },
    Document {
        source: InputContentSource,
        #[serde(skip_serializing_if = "Option::is_none")]
        metadata: Option<Value>,
    },
    /// Deprecated in the protocol; kept for wire compatibility with old clients.
    Binary {
        mime_type: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        data: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        filename: Option<String>,
    },
}

/// User message content: plain text or multimodal parts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UserContent {
    Text(String),
    Parts(Vec<InputContent>),
}

/// A developer message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeveloperMessage {
    pub id: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_value: Option<String>,
}

/// A system message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemMessage {
    pub id: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_value: Option<String>,
}

/// An assistant message, optionally carrying tool calls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantMessage {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_value: Option<String>,
}

/// A user message with plain-text or multimodal content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserMessage {
    pub id: String,
    pub content: UserContent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_value: Option<String>,
}

/// A tool result message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolMessage {
    pub id: String,
    pub content: String,
    pub tool_call_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_value: Option<String>,
}

/// An activity progress message emitted between chat messages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityMessage {
    pub id: String,
    pub activity_type: String,
    pub content: serde_json::Map<String, Value>,
}

/// A reasoning message containing the agent's internal reasoning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningMessage {
    pub id: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_value: Option<String>,
}

/// Any protocol message, discriminated by its `role` field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Message {
    Developer(DeveloperMessage),
    System(SystemMessage),
    Assistant(AssistantMessage),
    User(UserMessage),
    Tool(ToolMessage),
    Activity(ActivityMessage),
    Reasoning(ReasoningMessage),
}

impl Message {
    /// The role of this message.
    pub fn role(&self) -> Role {
        match self {
            Message::Developer(_) => Role::Developer,
            Message::System(_) => Role::System,
            Message::Assistant(_) => Role::Assistant,
            Message::User(_) => Role::User,
            Message::Tool(_) => Role::Tool,
            Message::Activity(_) => Role::Activity,
            Message::Reasoning(_) => Role::Reasoning,
        }
    }

    /// The unique id of this message.
    pub fn id(&self) -> &str {
        match self {
            Message::Developer(m) => &m.id,
            Message::System(m) => &m.id,
            Message::Assistant(m) => &m.id,
            Message::User(m) => &m.id,
            Message::Tool(m) => &m.id,
            Message::Activity(m) => &m.id,
            Message::Reasoning(m) => &m.id,
        }
    }
}
```

- [ ] **Step 5: Run tests to verify they pass, then commit**

Run: `cargo test -p ag-ui-protocol` → PASS. Then `cargo fmt --all && cargo clippy --workspace -- -D warnings`.

```bash
git add Cargo.toml crates/ag-ui-protocol
git commit -m "feat(protocol): workspace scaffold and message types"
```

---

### Task 2: Run input types

**Files:**
- Create: `crates/ag-ui-protocol/src/input.rs`
- Modify: `crates/ag-ui-protocol/src/lib.rs` (add `pub mod input; pub use input::*;`)
- Test: `crates/ag-ui-protocol/tests/wire.rs` (append)

**Interfaces:**
- Consumes: `Message` from Task 1.
- Produces: `ag_ui_protocol::{RunAgentInput, Tool, Context, Interrupt, ResumeEntry, ResumeStatus, State}`. `RunAgentInput` fields: `thread_id: String, run_id: String, parent_run_id: Option<String>, state: Value, messages: Vec<Message>, tools: Vec<Tool>, context: Vec<Context>, forwarded_props: Value, resume: Option<Vec<ResumeEntry>>`.

- [ ] **Step 1: Write the failing test** (append to `tests/wire.rs`)

```rust
#[test]
fn run_agent_input_parses_canonical_client_payload() {
    // Shape produced by the official TS HttpAgent.
    let wire = json!({
        "threadId": "thread-1",
        "runId": "run-1",
        "state": { "counter": 1 },
        "messages": [ { "role": "user", "id": "u1", "content": "hi" } ],
        "tools": [ { "name": "get_weather", "description": "weather lookup",
                     "parameters": { "type": "object", "properties": {} } } ],
        "context": [ { "description": "locale", "value": "en-US" } ],
        "forwardedProps": {},
        "resume": [ { "interruptId": "int-1", "status": "resolved", "payload": { "approved": true } } ]
    });
    let input: RunAgentInput = serde_json::from_value(wire).unwrap();
    assert_eq!(input.thread_id, "thread-1");
    assert_eq!(input.run_id, "run-1");
    assert_eq!(input.messages.len(), 1);
    assert_eq!(input.tools[0].name, "get_weather");
    assert_eq!(input.resume.as_ref().unwrap()[0].status, ResumeStatus::Resolved);
}

#[test]
fn run_agent_input_tolerates_minimal_payload() {
    // Lenient input: only ids are strictly required.
    let wire = json!({ "threadId": "t", "runId": "r" });
    let input: RunAgentInput = serde_json::from_value(wire).unwrap();
    assert!(input.messages.is_empty());
    assert!(input.state.is_null());
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p ag-ui-protocol` — FAIL: `RunAgentInput` not found.

- [ ] **Step 3: Implement `input.rs`**

`crates/ag-ui-protocol/src/input.rs` (complete file):

```rust
//! The request payload a client POSTs to start an agent run.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::message::Message;

/// Agent state travels as arbitrary JSON.
pub type State = Value;

/// A piece of contextual information passed to the agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    pub description: String,
    pub value: String,
}

/// A tool definition the client makes available to the agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub name: String,
    pub description: String,
    /// JSON Schema for the tool parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Value>,
}

/// A pause requested by the agent, carried in a `RUN_FINISHED` interrupt outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Interrupt {
    pub id: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_schema: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Map<String, Value>>,
}

/// How the client resolved an interrupt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResumeStatus {
    Resolved,
    Cancelled,
}

/// A per-interrupt response in the `resume` array of the next run's input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeEntry {
    pub interrupt_id: String,
    pub status: ResumeStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
}

/// Input for running an agent — the body of the client's POST request.
///
/// Deserialization is lenient (only the ids are required); serialization
/// always writes the required protocol fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunAgentInput {
    pub thread_id: String,
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_run_id: Option<String>,
    #[serde(default)]
    pub state: State,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub tools: Vec<Tool>,
    #[serde(default)]
    pub context: Vec<Context>,
    #[serde(default)]
    pub forwarded_props: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<Vec<ResumeEntry>>,
}
```

Update `lib.rs`: add `pub mod input;` and `pub use input::*;`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p ag-ui-protocol` → PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/ag-ui-protocol
git commit -m "feat(protocol): RunAgentInput and supporting run-input types"
```

---

### Task 3: Full event vocabulary (33 events)

**Files:**
- Create: `crates/ag-ui-protocol/src/events.rs`
- Modify: `crates/ag-ui-protocol/src/lib.rs` (add `pub mod events; pub use events::*;`)
- Test: `crates/ag-ui-protocol/tests/wire.rs` (append)

**Interfaces:**
- Consumes: `Message`, `TextMessageRole` (Task 1); `Interrupt`, `RunAgentInput`, `State` (Task 2).
- Produces: `ag_ui_protocol::{Event, BaseEvent, RunFinishedOutcome, ...}` plus the 33 `*Event` structs listed below. Every `*Event` struct has a `base: BaseEvent` field and `impl From<XEvent> for Event`. Later tasks construct events as `XEvent { base: BaseEvent::default(), ... }` and pass them via `Into<Event>`.

- [ ] **Step 1: Write the failing wire tests** (append to `tests/wire.rs`)

```rust
use ag_ui_protocol::events::*;

#[test]
fn event_wire_format_matches_reference_sdks() {
    let cases: Vec<(Event, serde_json::Value)> = vec![
        (
            Event::RunStarted(RunStartedEvent {
                base: BaseEvent::default(),
                thread_id: "t1".into(),
                run_id: "r1".into(),
                parent_run_id: None,
                input: None,
            }),
            json!({ "type": "RUN_STARTED", "threadId": "t1", "runId": "r1" }),
        ),
        (
            Event::TextMessageStart(TextMessageStartEvent {
                base: BaseEvent { timestamp: Some(1720000000000), raw_event: None },
                message_id: "m1".into(),
                role: TextMessageRole::Assistant,
                name: None,
            }),
            json!({ "type": "TEXT_MESSAGE_START", "timestamp": 1720000000000i64,
                    "messageId": "m1", "role": "assistant" }),
        ),
        (
            Event::TextMessageContent(TextMessageContentEvent {
                base: BaseEvent::default(),
                message_id: "m1".into(),
                delta: "Hello".into(),
            }),
            json!({ "type": "TEXT_MESSAGE_CONTENT", "messageId": "m1", "delta": "Hello" }),
        ),
        (
            Event::ToolCallStart(ToolCallStartEvent {
                base: BaseEvent::default(),
                tool_call_id: "tc1".into(),
                tool_call_name: "get_weather".into(),
                parent_message_id: Some("m1".into()),
            }),
            json!({ "type": "TOOL_CALL_START", "toolCallId": "tc1",
                    "toolCallName": "get_weather", "parentMessageId": "m1" }),
        ),
        (
            Event::StateDelta(StateDeltaEvent {
                base: BaseEvent::default(),
                delta: vec![json!({ "op": "replace", "path": "/counter", "value": 2 })],
            }),
            json!({ "type": "STATE_DELTA",
                    "delta": [ { "op": "replace", "path": "/counter", "value": 2 } ] }),
        ),
        (
            Event::RunFinished(RunFinishedEvent {
                base: BaseEvent::default(),
                thread_id: "t1".into(),
                run_id: "r1".into(),
                result: None,
                outcome: Some(RunFinishedOutcome::Interrupt {
                    interrupts: vec![ag_ui_protocol::Interrupt {
                        id: "int-1".into(),
                        reason: "approval".into(),
                        message: None,
                        tool_call_id: None,
                        response_schema: None,
                        expires_at: None,
                        metadata: None,
                    }],
                }),
            }),
            json!({ "type": "RUN_FINISHED", "threadId": "t1", "runId": "r1",
                    "outcome": { "type": "interrupt",
                        "interrupts": [ { "id": "int-1", "reason": "approval" } ] } }),
        ),
        (
            Event::ReasoningEncryptedValue(ReasoningEncryptedValueEvent {
                base: BaseEvent::default(),
                subtype: ReasoningEncryptedValueSubtype::ToolCall,
                entity_id: "tc1".into(),
                encrypted_value: "opaque".into(),
            }),
            json!({ "type": "REASONING_ENCRYPTED_VALUE", "subtype": "tool-call",
                    "entityId": "tc1", "encryptedValue": "opaque" }),
        ),
        (
            Event::ActivitySnapshot(ActivitySnapshotEvent {
                base: BaseEvent::default(),
                message_id: "act1".into(),
                activity_type: "search".into(),
                content: json!({ "query": "rust" }),
                replace: true,
            }),
            json!({ "type": "ACTIVITY_SNAPSHOT", "messageId": "act1",
                    "activityType": "search", "content": { "query": "rust" }, "replace": true }),
        ),
    ];

    for (event, expected) in cases {
        assert_eq!(serde_json::to_value(&event).unwrap(), expected, "serialize {expected}");
        let parsed: Event = serde_json::from_value(expected.clone()).unwrap();
        assert_eq!(parsed, event, "deserialize {expected}");
    }
}

#[test]
fn all_33_event_type_tags_deserialize() {
    // Every discriminator the protocol defines must map to a variant.
    let tags = [
        "TEXT_MESSAGE_START", "TEXT_MESSAGE_CONTENT", "TEXT_MESSAGE_END", "TEXT_MESSAGE_CHUNK",
        "THINKING_TEXT_MESSAGE_START", "THINKING_TEXT_MESSAGE_CONTENT", "THINKING_TEXT_MESSAGE_END",
        "TOOL_CALL_START", "TOOL_CALL_ARGS", "TOOL_CALL_END", "TOOL_CALL_CHUNK", "TOOL_CALL_RESULT",
        "THINKING_START", "THINKING_END",
        "STATE_SNAPSHOT", "STATE_DELTA", "MESSAGES_SNAPSHOT",
        "ACTIVITY_SNAPSHOT", "ACTIVITY_DELTA",
        "RAW", "CUSTOM",
        "RUN_STARTED", "RUN_FINISHED", "RUN_ERROR",
        "STEP_STARTED", "STEP_FINISHED",
        "REASONING_START", "REASONING_MESSAGE_START", "REASONING_MESSAGE_CONTENT",
        "REASONING_MESSAGE_END", "REASONING_MESSAGE_CHUNK", "REASONING_END",
        "REASONING_ENCRYPTED_VALUE",
    ];
    assert_eq!(tags.len(), 33);
    for tag in tags {
        // Build the minimal payload each tag needs; unknown-field tolerance
        // means we can send a superset for all of them.
        let payload = json!({
            "type": tag,
            "messageId": "m", "delta": "d", "role": if tag.starts_with("REASONING_MESSAGE_START") { "reasoning" } else { "assistant" },
            "toolCallId": "tc", "toolCallName": "n", "content": "c",
            "threadId": "t", "runId": "r", "stepName": "s", "message": "err",
            "snapshot": {}, "messages": [], "event": {}, "name": "n", "value": {},
            "activityType": "a", "patch": [], "subtype": "message",
            "entityId": "e", "encryptedValue": "v", "title": "ti"
        });
        let parsed: Result<Event, _> = serde_json::from_value(payload);
        assert!(parsed.is_ok(), "tag {tag} failed: {:?}", parsed.err());
    }
}
```

Note: `STATE_DELTA` requires `"delta"` as an array while `TEXT_MESSAGE_CONTENT` requires a string — if the superset payload trick fails for a tag, give that tag its own minimal payload in a small `match` instead. Correct behavior beats clever test setup.

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p ag-ui-protocol` — FAIL: `events` module missing.

- [ ] **Step 3: Implement `events.rs`**

`crates/ag-ui-protocol/src/events.rs` (complete file):

```rust
//! The 33 protocol events and the tagged [`Event`] union.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::input::{Interrupt, RunAgentInput, State};
use crate::message::{Message, TextMessageRole};

/// Fields shared by every event.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseEvent {
    /// Unix timestamp in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<i64>,
    /// The original framework event this was translated from, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_event: Option<Value>,
}

/// How a run ended: normally, or paused on interrupts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum RunFinishedOutcome {
    Success,
    Interrupt { interrupts: Vec<Interrupt> },
}

/// Role literal used by reasoning message events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningRole {
    #[default]
    Reasoning,
}

/// Role literal used by tool call result events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolResultRole {
    #[default]
    Tool,
}

/// What a `REASONING_ENCRYPTED_VALUE` event's payload belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReasoningEncryptedValueSubtype {
    #[serde(rename = "tool-call")]
    ToolCall,
    #[serde(rename = "message")]
    Message,
}

fn default_true() -> bool {
    true
}

// ---- lifecycle -------------------------------------------------------------

/// A run has started.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunStartedEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub thread_id: String,
    pub run_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Box<RunAgentInput>>,
}

/// A run has finished (successfully or paused on interrupts).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunFinishedEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub thread_id: String,
    pub run_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<RunFinishedOutcome>,
}

/// A run has errored; the stream ends after this event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunErrorEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// A named step has started.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepStartedEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub step_name: String,
}

/// A named step has finished.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepFinishedEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub step_name: String,
}

// ---- text messages ---------------------------------------------------------

/// Start of a streamed text message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextMessageStartEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
    #[serde(default)]
    pub role: TextMessageRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A chunk of text message content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextMessageContentEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
    pub delta: String,
}

/// End of a streamed text message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextMessageEndEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
}

/// Self-contained text chunk (start/content/end folded into one event).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextMessageChunkEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<TextMessageRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

// ---- thinking --------------------------------------------------------------

/// Start of a thinking step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingStartEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// End of a thinking step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingEndEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
}

/// Start of a thinking text message (inside a thinking step).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingTextMessageStartEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
}

/// A chunk of thinking text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingTextMessageContentEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub delta: String,
}

/// End of a thinking text message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingTextMessageEndEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
}

// ---- tool calls ------------------------------------------------------------

/// Start of a tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallStartEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub tool_call_id: String,
    pub tool_call_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_message_id: Option<String>,
}

/// A chunk of tool call arguments (stringified JSON delta).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallArgsEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub tool_call_id: String,
    pub delta: String,
}

/// End of a tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallEndEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub tool_call_id: String,
}

/// Self-contained tool-call chunk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallChunkEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_message_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
}

/// The result of a tool call, as a message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallResultEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
    pub tool_call_id: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<ToolResultRole>,
}

// ---- state -----------------------------------------------------------------

/// Full state replacement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateSnapshotEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub snapshot: State,
}

/// Incremental state update as a JSON Patch (RFC 6902) operation list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateDeltaEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub delta: Vec<Value>,
}

/// Full conversation history replacement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagesSnapshotEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub messages: Vec<Message>,
}

// ---- activity --------------------------------------------------------------

/// Snapshot of an activity message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySnapshotEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
    pub activity_type: String,
    pub content: Value,
    #[serde(default = "default_true")]
    pub replace: bool,
}

/// JSON Patch delta for an activity message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityDeltaEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
    pub activity_type: String,
    pub patch: Vec<Value>,
}

// ---- reasoning -------------------------------------------------------------

/// Start of a reasoning phase.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningStartEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
}

/// Start of a reasoning message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningMessageStartEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
    #[serde(default)]
    pub role: ReasoningRole,
}

/// A chunk of reasoning message content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningMessageContentEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
    pub delta: String,
}

/// End of a reasoning message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningMessageEndEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
}

/// Self-contained reasoning chunk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningMessageChunkEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
}

/// End of a reasoning phase.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningEndEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub message_id: String,
}

/// Encrypted (zero-data-retention) reasoning payload for a message or tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReasoningEncryptedValueEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub subtype: ReasoningEncryptedValueSubtype,
    pub entity_id: String,
    pub encrypted_value: String,
}

// ---- passthrough -----------------------------------------------------------

/// A raw framework event passed through unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub event: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// An application-defined custom event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomEvent {
    #[serde(flatten)]
    pub base: BaseEvent,
    pub name: String,
    pub value: Value,
}

// ---- the union -------------------------------------------------------------

/// Any AG-UI protocol event, discriminated by its `type` field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Event {
    TextMessageStart(TextMessageStartEvent),
    TextMessageContent(TextMessageContentEvent),
    TextMessageEnd(TextMessageEndEvent),
    TextMessageChunk(TextMessageChunkEvent),
    ThinkingTextMessageStart(ThinkingTextMessageStartEvent),
    ThinkingTextMessageContent(ThinkingTextMessageContentEvent),
    ThinkingTextMessageEnd(ThinkingTextMessageEndEvent),
    ToolCallStart(ToolCallStartEvent),
    ToolCallArgs(ToolCallArgsEvent),
    ToolCallEnd(ToolCallEndEvent),
    ToolCallChunk(ToolCallChunkEvent),
    ToolCallResult(ToolCallResultEvent),
    ThinkingStart(ThinkingStartEvent),
    ThinkingEnd(ThinkingEndEvent),
    StateSnapshot(StateSnapshotEvent),
    StateDelta(StateDeltaEvent),
    MessagesSnapshot(MessagesSnapshotEvent),
    ActivitySnapshot(ActivitySnapshotEvent),
    ActivityDelta(ActivityDeltaEvent),
    Raw(RawEvent),
    Custom(CustomEvent),
    RunStarted(RunStartedEvent),
    RunFinished(RunFinishedEvent),
    RunError(RunErrorEvent),
    StepStarted(StepStartedEvent),
    StepFinished(StepFinishedEvent),
    ReasoningStart(ReasoningStartEvent),
    ReasoningMessageStart(ReasoningMessageStartEvent),
    ReasoningMessageContent(ReasoningMessageContentEvent),
    ReasoningMessageEnd(ReasoningMessageEndEvent),
    ReasoningMessageChunk(ReasoningMessageChunkEvent),
    ReasoningEnd(ReasoningEndEvent),
    ReasoningEncryptedValue(ReasoningEncryptedValueEvent),
}

macro_rules! impl_from_event {
    ($($variant:ident($ty:ty)),* $(,)?) => {
        $(impl From<$ty> for Event {
            fn from(e: $ty) -> Event { Event::$variant(e) }
        })*
    };
}

impl_from_event!(
    TextMessageStart(TextMessageStartEvent),
    TextMessageContent(TextMessageContentEvent),
    TextMessageEnd(TextMessageEndEvent),
    TextMessageChunk(TextMessageChunkEvent),
    ThinkingTextMessageStart(ThinkingTextMessageStartEvent),
    ThinkingTextMessageContent(ThinkingTextMessageContentEvent),
    ThinkingTextMessageEnd(ThinkingTextMessageEndEvent),
    ToolCallStart(ToolCallStartEvent),
    ToolCallArgs(ToolCallArgsEvent),
    ToolCallEnd(ToolCallEndEvent),
    ToolCallChunk(ToolCallChunkEvent),
    ToolCallResult(ToolCallResultEvent),
    ThinkingStart(ThinkingStartEvent),
    ThinkingEnd(ThinkingEndEvent),
    StateSnapshot(StateSnapshotEvent),
    StateDelta(StateDeltaEvent),
    MessagesSnapshot(MessagesSnapshotEvent),
    ActivitySnapshot(ActivitySnapshotEvent),
    ActivityDelta(ActivityDeltaEvent),
    Raw(RawEvent),
    Custom(CustomEvent),
    RunStarted(RunStartedEvent),
    RunFinished(RunFinishedEvent),
    RunError(RunErrorEvent),
    StepStarted(StepStartedEvent),
    StepFinished(StepFinishedEvent),
    ReasoningStart(ReasoningStartEvent),
    ReasoningMessageStart(ReasoningMessageStartEvent),
    ReasoningMessageContent(ReasoningMessageContentEvent),
    ReasoningMessageEnd(ReasoningMessageEndEvent),
    ReasoningMessageChunk(ReasoningMessageChunkEvent),
    ReasoningEnd(ReasoningEndEvent),
    ReasoningEncryptedValue(ReasoningEncryptedValueEvent),
);
```

Update `lib.rs`: add `pub mod events;` and `pub use events::*;`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p ag-ui-protocol` → PASS (fix the superset-payload test per the note in Step 1 if any tag rejects it).

- [ ] **Step 5: Commit**

```bash
git add crates/ag-ui-protocol
git commit -m "feat(protocol): complete 33-event vocabulary with wire-format tests"
```

---

### Task 4: Capabilities types

**Files:**
- Create: `crates/ag-ui-protocol/src/capabilities.rs`
- Modify: `crates/ag-ui-protocol/src/lib.rs` (add `pub mod capabilities; pub use capabilities::*;`)
- Test: inline `#[cfg(test)]` in `capabilities.rs`

**Interfaces:**
- Consumes: `Tool` (Task 2).
- Produces: `ag_ui_protocol::AgentCapabilities` (all fields `Option`, all sub-structs below). Task 7's `Agent::capabilities()` returns `Option<AgentCapabilities>`.

- [ ] **Step 1: Write the failing test** (bottom of the new file — write the test module first, referencing types that don't exist yet)

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn capabilities_serialize_sparse_and_camel_case() {
        let caps = AgentCapabilities {
            identity: Some(IdentityCapabilities {
                name: Some("demo".into()),
                r#type: Some("rust".into()),
                ..Default::default()
            }),
            transport: Some(TransportCapabilities {
                streaming: Some(true),
                ..Default::default()
            }),
            human_in_the_loop: Some(HumanInTheLoopCapabilities {
                interrupts: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&caps).unwrap(),
            json!({
                "identity": { "name": "demo", "type": "rust" },
                "transport": { "streaming": true },
                "humanInTheLoop": { "interrupts": true }
            })
        );
    }
}
```

- [ ] **Step 2: Run to verify it fails**

Run: `cargo test -p ag-ui-protocol capabilities` — FAIL (types missing).

- [ ] **Step 3: Implement the capability structs**

Port `references/ag-ui/sdks/python/ag_ui/core/capabilities.py` 1:1. Every struct: `#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]`, `#[serde(rename_all = "camelCase")]`, every field `Option` with `#[serde(skip_serializing_if = "Option::is_none")]` and `#[serde(default)]` via struct-level default derive. The full field inventory (names must match exactly):

```rust
pub struct SubAgentInfo { name: String /* required */, description: Option<String> }
pub struct IdentityCapabilities { name, r#type /* serde renames to "type" automatically? NO — add #[serde(rename = "type")] */, description, version, provider, documentation_url, metadata: Option<serde_json::Map<String, Value>> } // all Option<String> unless noted
pub struct TransportCapabilities { streaming, websocket, http_binary, push_notifications, resumable } // all Option<bool>
pub struct ToolsCapabilities { supported: Option<bool>, items: Option<Vec<Tool>>, parallel_calls: Option<bool>, client_provided: Option<bool> }
pub struct OutputCapabilities { structured_output: Option<bool>, supported_mime_types: Option<Vec<String>> }
pub struct StateCapabilities { snapshots, deltas, memory, persistent_state } // Option<bool>
pub struct MultiAgentCapabilities { supported, delegation, handoffs: Option<bool>, sub_agents: Option<Vec<SubAgentInfo>> }
pub struct ReasoningCapabilities { supported, streaming, encrypted } // Option<bool>
pub struct MultimodalInputCapabilities { image, audio, video, pdf, file } // Option<bool>
pub struct MultimodalOutputCapabilities { image, audio } // Option<bool>
pub struct MultimodalCapabilities { input: Option<MultimodalInputCapabilities>, output: Option<MultimodalOutputCapabilities> }
pub struct ExecutionCapabilities { code_execution: Option<bool>, sandboxed: Option<bool>, max_iterations: Option<i64>, max_execution_time: Option<i64> }
pub struct HumanInTheLoopCapabilities { supported, approvals, interventions, feedback, interrupts, approve_with_edits } // Option<bool>
pub struct AgentCapabilities { identity, transport, tools, output, state, multi_agent, reasoning, multimodal, execution, human_in_the_loop, custom: Option<serde_json::Map<String, Value>> }
```

Write each struct out fully in Rust with the derives and serde attributes from the pattern above (the pseudo-listing compresses only the repetition; the field names and types are all present). `IdentityCapabilities.r#type` needs `#[serde(rename = "type")]`. `SubAgentInfo.name` is the one required (non-`Option`) field in the module — implement `SubAgentInfo` without `Default` or give it a manual one with an empty name; prefer requiring it in a constructor: `SubAgentInfo { pub name: String, pub description: Option<String> }` with `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]` only.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p ag-ui-protocol` → PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/ag-ui-protocol
git commit -m "feat(protocol): agent capabilities descriptor"
```

---

### Task 5: `ag-ui-server` crate — errors + SSE encoder

**Files:**
- Create: `crates/ag-ui-server/Cargo.toml`
- Create: `crates/ag-ui-server/src/lib.rs`
- Create: `crates/ag-ui-server/src/error.rs`
- Create: `crates/ag-ui-server/src/encoder.rs`
- Test: inline `#[cfg(test)]` in `encoder.rs`

**Interfaces:**
- Consumes: `ag_ui_protocol::Event`.
- Produces: `ag_ui_server::{AgentError, EventEncoder, SSE_CONTENT_TYPE, AGUI_PROTO_MEDIA_TYPE}`. `AgentError` variants: `ClientDisconnected` and `Failed { message: String, code: Option<String> }`; constructors `AgentError::msg(impl Into<String>)`, `AgentError::with_code(msg, code)`; method `fn code(&self) -> Option<String>`. `EventEncoder::new(accept: Option<&str>)`, `fn content_type(&self) -> &'static str`, `fn encode(&self, event: &Event) -> String`.

- [ ] **Step 1: Create the crate**

```bash
mkdir -p crates/ag-ui-server/src crates/ag-ui-server/tests
cd crates/ag-ui-server
cargo init --lib --name ag-ui-server
cargo add serde_json thiserror uuid --features uuid/v4
cargo add serde --features derive
cargo add futures-util tokio-stream json-patch
cargo add tokio --features sync,rt,macros,time
cargo add ag-ui-protocol --path ../ag-ui-protocol
cargo add --dev tokio --features full
```

`Cargo.toml` package section mirrors Task 1 (workspace-inherited edition/license; description: "Server-side runtime for the AG-UI protocol: agent trait, event streaming, SSE encoding, Axum integration.").

`src/lib.rs`:

```rust
//! Server-side runtime for the AG-UI (Agent-User Interaction) protocol.

pub mod encoder;
pub mod error;

pub use ag_ui_protocol as protocol;
pub use encoder::{AGUI_PROTO_MEDIA_TYPE, EventEncoder, SSE_CONTENT_TYPE};
pub use error::AgentError;
```

- [ ] **Step 2: Write the failing encoder test** (in `encoder.rs`)

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use ag_ui_protocol::{BaseEvent, Event, RunErrorEvent};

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
}
```

- [ ] **Step 3: Run to verify it fails, then implement**

Run: `cargo test -p ag-ui-server` — FAIL.

`src/error.rs`:

```rust
//! Errors surfaced by agent implementations and the run pipeline.

/// Error returned by [`crate::Agent::run`] or the event pipeline.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    /// The client went away; emitting further events is pointless.
    #[error("client disconnected")]
    ClientDisconnected,
    /// The agent failed; becomes a `RUN_ERROR` event on the stream.
    #[error("{message}")]
    Failed { message: String, code: Option<String> },
}

impl AgentError {
    /// A failure with a message only.
    pub fn msg(message: impl Into<String>) -> Self {
        Self::Failed { message: message.into(), code: None }
    }

    /// A failure with a message and a machine-readable code.
    pub fn with_code(message: impl Into<String>, code: impl Into<String>) -> Self {
        Self::Failed { message: message.into(), code: Some(code.into()) }
    }

    /// The machine-readable error code, if any.
    pub fn code(&self) -> Option<String> {
        match self {
            Self::Failed { code, .. } => code.clone(),
            Self::ClientDisconnected => None,
        }
    }
}
```

`src/encoder.rs`:

```rust
//! Encodes protocol events for transport.

use ag_ui_protocol::Event;

/// Content type for SSE streams.
pub const SSE_CONTENT_TYPE: &str = "text/event-stream";
/// Media type for the (not yet implemented) protobuf binary transport.
pub const AGUI_PROTO_MEDIA_TYPE: &str = "application/vnd.ag-ui.event+proto";

/// Encodes events as SSE frames (`data: {json}\n\n`).
///
/// Takes the request's `Accept` header so a future protobuf transport can
/// negotiate; today every accept value yields SSE, matching the Python SDK.
#[derive(Debug, Default)]
pub struct EventEncoder;

impl EventEncoder {
    /// Create an encoder for a request with the given `Accept` header.
    pub fn new(_accept: Option<&str>) -> Self {
        // ponytail: SSE-only, matching the official Python SDK. Add protobuf
        // negotiation here when a real client asks for AGUI_PROTO_MEDIA_TYPE.
        EventEncoder
    }

    /// The content type of the encoded stream.
    pub fn content_type(&self) -> &'static str {
        SSE_CONTENT_TYPE
    }

    /// Encode one event as an SSE frame.
    pub fn encode(&self, event: &Event) -> String {
        let json = serde_json::to_string(event)
            .expect("protocol events always serialize: string keys only");
        format!("data: {json}\n\n")
    }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p ag-ui-server` → PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/ag-ui-server Cargo.toml
git commit -m "feat(server): crate scaffold, AgentError, SSE event encoder"
```

---

### Task 6: Event sequence verifier

**Files:**
- Create: `crates/ag-ui-server/src/verify.rs`
- Modify: `crates/ag-ui-server/src/lib.rs` (add `pub mod verify; pub use verify::{EventVerifier, VerifyError};`)
- Test: inline `#[cfg(test)]` in `verify.rs`

**Interfaces:**
- Consumes: `ag_ui_protocol::Event`.
- Produces: `EventVerifier::default()` with `fn check(&mut self, event: &Event) -> Result<(), VerifyError>`. `VerifyError` implements `Display` + `std::error::Error`. Task 7's pipeline wraps the stream with this.

The rules are a direct port of `references/ag-ui/sdks/typescript/packages/client/src/verify/verify.ts` (read it side-by-side while implementing):

1. After `RUN_ERROR`: no further events, ever.
2. After `RUN_FINISHED`: only `RUN_ERROR` or `RUN_STARTED` (which resets all per-run state and starts a new run).
3. First event must be `RUN_STARTED` or `RUN_ERROR`.
4. `RUN_STARTED` while a run is active (started, not finished) is an error.
5. Text messages: `TEXT_MESSAGE_START` registers `message_id` as active (duplicate start = error); `CONTENT`/`END` require it active; `END` deactivates.
6. Tool calls: same start/args/end discipline keyed by `tool_call_id`.
7. Steps: same start/finish discipline keyed by `step_name`.
8. `RUN_FINISHED` is an error while any message, tool call, or step is still active.
9. Thinking: `THINKING_START`/`THINKING_END` toggle a flag (double start / end-without-start = error); `THINKING_TEXT_MESSAGE_START/CONTENT/END` require the thinking flag and their own message flag.
10. Everything else (chunks, state, activity, reasoning, raw, custom): allowed anywhere inside a run.

- [ ] **Step 1: Write the failing tests**

```rust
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
        for e in [run_started(), text_start("m1"), text_end("m1"), run_finished()] {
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
        for e in [run_started(), run_finished(), run_started(), text_start("m1"),
                  text_end("m1"), run_finished()] {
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
        })).unwrap();
        assert!(v.check(&run_finished()).is_err());
    }

    #[test]
    fn run_started_during_active_run_fails() {
        let mut v = EventVerifier::default();
        v.check(&run_started()).unwrap();
        assert!(v.check(&run_started()).is_err());
    }
}
```

- [ ] **Step 2: Run to verify failure, then implement**

Run: `cargo test -p ag-ui-server verify` — FAIL. Then implement:

```rust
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
            return fail("run has already errored with RUN_ERROR; no further events allowed".into());
        }
        if self.run_finished
            && !matches!(event, Event::RunError(_) | Event::RunStarted(_))
        {
            return fail("run already finished with RUN_FINISHED; only RUN_STARTED or RUN_ERROR may follow".into());
        }
        if !self.first_seen {
            self.first_seen = true;
            if !matches!(event, Event::RunStarted(_) | Event::RunError(_)) {
                return fail("first event must be RUN_STARTED".into());
            }
        } else if matches!(event, Event::RunStarted(_)) {
            if self.run_started && !self.run_finished {
                return fail("RUN_STARTED while a run is still active; finish it with RUN_FINISHED first".into());
            }
            if self.run_finished {
                // New sequential run: reset per-run state.
                *self = EventVerifier { first_seen: true, ..Default::default() };
            }
        }

        match event {
            Event::RunStarted(_) => {
                self.run_started = true;
            }
            Event::RunFinished(_) => {
                if !self.active_steps.is_empty() {
                    return fail(format!("RUN_FINISHED with active steps: {:?}", self.active_steps));
                }
                if !self.active_messages.is_empty() {
                    return fail(format!("RUN_FINISHED with active text messages: {:?}", self.active_messages));
                }
                if !self.active_tool_calls.is_empty() {
                    return fail(format!("RUN_FINISHED with active tool calls: {:?}", self.active_tool_calls));
                }
                self.run_finished = true;
            }
            Event::RunError(_) => {
                self.run_error = true;
            }
            Event::TextMessageStart(e) => {
                if !self.active_messages.insert(e.message_id.clone()) {
                    return fail(format!("TEXT_MESSAGE_START: message '{}' already in progress", e.message_id));
                }
            }
            Event::TextMessageContent(e) => {
                if !self.active_messages.contains(&e.message_id) {
                    return fail(format!("TEXT_MESSAGE_CONTENT: no active message '{}'", e.message_id));
                }
            }
            Event::TextMessageEnd(e) => {
                if !self.active_messages.remove(&e.message_id) {
                    return fail(format!("TEXT_MESSAGE_END: no active message '{}'", e.message_id));
                }
            }
            Event::ToolCallStart(e) => {
                if !self.active_tool_calls.insert(e.tool_call_id.clone()) {
                    return fail(format!("TOOL_CALL_START: tool call '{}' already in progress", e.tool_call_id));
                }
            }
            Event::ToolCallArgs(e) => {
                if !self.active_tool_calls.contains(&e.tool_call_id) {
                    return fail(format!("TOOL_CALL_ARGS: no active tool call '{}'", e.tool_call_id));
                }
            }
            Event::ToolCallEnd(e) => {
                if !self.active_tool_calls.remove(&e.tool_call_id) {
                    return fail(format!("TOOL_CALL_END: no active tool call '{}'", e.tool_call_id));
                }
            }
            Event::StepStarted(e) => {
                if !self.active_steps.insert(e.step_name.clone()) {
                    return fail(format!("STEP_STARTED: step '{}' already active", e.step_name));
                }
            }
            Event::StepFinished(e) => {
                if !self.active_steps.remove(&e.step_name) {
                    return fail(format!("STEP_FINISHED: step '{}' was not started", e.step_name));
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
                    return fail("THINKING_TEXT_MESSAGE_START: a thinking message is already in progress".into());
                }
                self.thinking_message = true;
            }
            Event::ThinkingTextMessageContent(_) => {
                if !self.thinking_message {
                    return fail("THINKING_TEXT_MESSAGE_CONTENT: no active thinking message".into());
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
```

- [ ] **Step 3: Run tests to verify they pass**

Run: `cargo test -p ag-ui-server` → PASS.

- [ ] **Step 4: Commit**

```bash
git add crates/ag-ui-server
git commit -m "feat(server): event-sequence verifier ported from reference client"
```

---

### Task 7: Agent trait, EventEmitter, run pipeline

**Files:**
- Create: `crates/ag-ui-server/src/agent.rs`
- Create: `crates/ag-ui-server/src/emitter.rs`
- Create: `crates/ag-ui-server/src/pipeline.rs`
- Modify: `crates/ag-ui-server/src/lib.rs`
- Test: `crates/ag-ui-server/tests/pipeline.rs`

**Interfaces:**
- Consumes: `Event`, `RunAgentInput`, event structs (Task 3); `AgentError` (Task 5); `EventVerifier` (Task 6); `AgentCapabilities` (Task 4).
- Produces:
  - `trait Agent: Send + Sync + 'static { fn run(&self, input: RunAgentInput, emitter: EventEmitter) -> impl Future<Output = Result<RunOutcome, AgentError>> + Send; fn capabilities(&self) -> Option<AgentCapabilities> { None } }`
  - `enum RunOutcome { Success { result: Option<Value> }, Interrupt(Vec<Interrupt>) }` with `RunOutcome::success()` and `RunOutcome::with_result(Value)`.
  - `EventEmitter::emit(&self, impl Into<Event>) -> Result<(), AgentError>` (async).
  - `fn run_agent<A: Agent>(agent: Arc<A>, input: RunAgentInput) -> impl Stream<Item = Event> + Send + 'static` — requires a tokio runtime.

- [ ] **Step 1: Write the failing pipeline test**

`crates/ag-ui-server/tests/pipeline.rs`:

```rust
use std::sync::Arc;

use ag_ui_protocol::*;
use ag_ui_server::{Agent, AgentError, EventEmitter, RunOutcome, run_agent};
use futures_util::StreamExt;

struct HelloAgent;

impl Agent for HelloAgent {
    async fn run(&self, _input: RunAgentInput, emitter: EventEmitter) -> Result<RunOutcome, AgentError> {
        emitter.emit(TextMessageStartEvent {
            base: BaseEvent::default(),
            message_id: "m1".into(),
            role: TextMessageRole::Assistant,
            name: None,
        }).await?;
        emitter.emit(TextMessageContentEvent {
            base: BaseEvent::default(),
            message_id: "m1".into(),
            delta: "Hello world!".into(),
        }).await?;
        emitter.emit(TextMessageEndEvent {
            base: BaseEvent::default(),
            message_id: "m1".into(),
        }).await?;
        Ok(RunOutcome::success())
    }
}

struct FailingAgent;

impl Agent for FailingAgent {
    async fn run(&self, _input: RunAgentInput, _emitter: EventEmitter) -> Result<RunOutcome, AgentError> {
        Err(AgentError::with_code("model exploded", "MODEL_ERROR"))
    }
}

struct MisbehavingAgent; // emits CONTENT without START → verifier must kill the run

impl Agent for MisbehavingAgent {
    async fn run(&self, _input: RunAgentInput, emitter: EventEmitter) -> Result<RunOutcome, AgentError> {
        emitter.emit(TextMessageContentEvent {
            base: BaseEvent::default(),
            message_id: "ghost".into(),
            delta: "x".into(),
        }).await?;
        Ok(RunOutcome::success())
    }
}

fn input() -> RunAgentInput {
    serde_json::from_value(serde_json::json!({ "threadId": "t1", "runId": "r1" })).unwrap()
}

#[tokio::test]
async fn run_is_framed_with_started_and_finished() {
    let events: Vec<Event> = run_agent(Arc::new(HelloAgent), input()).collect().await;
    assert!(matches!(&events[0], Event::RunStarted(e) if e.thread_id == "t1" && e.run_id == "r1"));
    assert!(matches!(events.last().unwrap(),
        Event::RunFinished(e) if e.outcome == Some(RunFinishedOutcome::Success)));
    assert_eq!(events.len(), 5); // started, msg start/content/end, finished
}

#[tokio::test]
async fn agent_error_becomes_run_error_event() {
    let events: Vec<Event> = run_agent(Arc::new(FailingAgent), input()).collect().await;
    assert!(matches!(events.last().unwrap(),
        Event::RunError(e) if e.message == "model exploded" && e.code.as_deref() == Some("MODEL_ERROR")));
}

#[tokio::test]
async fn protocol_violation_truncates_stream_with_run_error() {
    let events: Vec<Event> = run_agent(Arc::new(MisbehavingAgent), input()).collect().await;
    assert!(matches!(events.last().unwrap(),
        Event::RunError(e) if e.code.as_deref() == Some("AGUI_PROTOCOL_VIOLATION")));
}

#[tokio::test]
async fn interrupt_outcome_reaches_run_finished() {
    struct InterruptingAgent;
    impl Agent for InterruptingAgent {
        async fn run(&self, _i: RunAgentInput, _e: EventEmitter) -> Result<RunOutcome, AgentError> {
            Ok(RunOutcome::Interrupt(vec![Interrupt {
                id: "int-1".into(), reason: "approval".into(), message: None,
                tool_call_id: None, response_schema: None, expires_at: None, metadata: None,
            }]))
        }
    }
    let events: Vec<Event> = run_agent(Arc::new(InterruptingAgent), input()).collect().await;
    match events.last().unwrap() {
        Event::RunFinished(e) => match &e.outcome {
            Some(RunFinishedOutcome::Interrupt { interrupts }) => assert_eq!(interrupts[0].id, "int-1"),
            other => panic!("expected interrupt outcome, got {other:?}"),
        },
        other => panic!("expected RUN_FINISHED, got {other:?}"),
    }
}
```

- [ ] **Step 2: Run to verify failure**

Run: `cargo test -p ag-ui-server --test pipeline` — FAIL (types missing).

- [ ] **Step 3: Implement agent, emitter, pipeline**

`src/agent.rs`:

```rust
//! The trait agent authors implement.

use serde_json::Value;

use ag_ui_protocol::capabilities::AgentCapabilities;
use ag_ui_protocol::{Interrupt, RunAgentInput};

use crate::emitter::EventEmitter;
use crate::error::AgentError;

/// How a successful run ended.
#[derive(Debug, Clone, PartialEq)]
pub enum RunOutcome {
    /// Normal completion, with an optional structured result.
    Success { result: Option<Value> },
    /// Pause on one or more interrupts; the client resumes via `RunAgentInput.resume`.
    Interrupt(Vec<Interrupt>),
}

impl RunOutcome {
    /// Normal completion with no result payload.
    pub fn success() -> Self {
        RunOutcome::Success { result: None }
    }

    /// Normal completion with a structured result.
    pub fn with_result(result: Value) -> Self {
        RunOutcome::Success { result: Some(result) }
    }
}

/// An AG-UI agent. Implement `run` to stream events for one run.
///
/// The pipeline emits `RUN_STARTED` before calling `run` and `RUN_FINISHED`
/// (from the returned [`RunOutcome`]) or `RUN_ERROR` (from the returned error)
/// after — implementations must not emit those lifecycle events themselves.
pub trait Agent: Send + Sync + 'static {
    /// Handle one run: read `input`, stream events through `emitter`.
    fn run(
        &self,
        input: RunAgentInput,
        emitter: EventEmitter,
    ) -> impl Future<Output = Result<RunOutcome, AgentError>> + Send;

    /// Optional capability descriptor for discovery UIs.
    fn capabilities(&self) -> Option<AgentCapabilities> {
        None
    }
}
```

`src/emitter.rs` (Task 8 extends this; keep only `new` + `emit` for now):

```rust
//! Channel handle agents write protocol events to.

use ag_ui_protocol::Event;
use tokio::sync::mpsc;

use crate::error::AgentError;

/// Sends events into the run's outgoing stream.
#[derive(Clone)]
pub struct EventEmitter {
    tx: mpsc::Sender<Event>,
}

impl EventEmitter {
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
}
```

`src/pipeline.rs`:

```rust
//! Wires an [`Agent`] into a framed, verified event stream.

use std::future;
use std::sync::Arc;

use futures_util::{Stream, StreamExt};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use ag_ui_protocol::{
    BaseEvent, Event, RunAgentInput, RunErrorEvent, RunFinishedEvent, RunFinishedOutcome,
    RunStartedEvent,
};

use crate::agent::{Agent, RunOutcome};
use crate::emitter::EventEmitter;
use crate::verify::EventVerifier;

/// Error code attached to `RUN_ERROR` events produced by the verifier.
pub const PROTOCOL_VIOLATION_CODE: &str = "AGUI_PROTOCOL_VIOLATION";

/// Run `agent` for `input`, producing the complete framed event stream:
/// `RUN_STARTED`, the agent's events, then `RUN_FINISHED` or `RUN_ERROR`.
///
/// Every event passes through [`EventVerifier`]; a protocol violation
/// replaces the offending event with a terminal `RUN_ERROR`.
///
/// Must be called within a tokio runtime (the agent runs on a spawned task).
pub fn run_agent<A: Agent>(
    agent: Arc<A>,
    input: RunAgentInput,
) -> impl Stream<Item = Event> + Send + 'static {
    let (tx, rx) = mpsc::channel::<Event>(64);

    tokio::spawn(async move {
        let emitter = EventEmitter::new(tx);
        let thread_id = input.thread_id.clone();
        let run_id = input.run_id.clone();

        let started = RunStartedEvent {
            base: BaseEvent::default(),
            thread_id: thread_id.clone(),
            run_id: run_id.clone(),
            parent_run_id: input.parent_run_id.clone(),
            input: None,
        };
        if emitter.emit(started).await.is_err() {
            return; // client gone before we started
        }

        match agent.run(input, emitter.clone()).await {
            Ok(outcome) => {
                let (result, outcome) = match outcome {
                    RunOutcome::Success { result } => (result, RunFinishedOutcome::Success),
                    RunOutcome::Interrupt(interrupts) => {
                        (None, RunFinishedOutcome::Interrupt { interrupts })
                    }
                };
                let _ = emitter
                    .emit(RunFinishedEvent {
                        base: BaseEvent::default(),
                        thread_id,
                        run_id,
                        result,
                        outcome: Some(outcome),
                    })
                    .await;
            }
            Err(err) => {
                let code = err.code();
                let _ = emitter
                    .emit(RunErrorEvent {
                        base: BaseEvent::default(),
                        message: err.to_string(),
                        code,
                    })
                    .await;
            }
        }
    });

    verified(ReceiverStream::new(rx))
}

/// Wrap a stream with protocol-ordering verification.
fn verified(
    stream: impl Stream<Item = Event> + Send + 'static,
) -> impl Stream<Item = Event> + Send + 'static {
    stream.scan(
        (EventVerifier::default(), false),
        |(verifier, dead), event| {
            if *dead {
                return future::ready(None);
            }
            let out = match verifier.check(&event) {
                Ok(()) => event,
                Err(err) => {
                    *dead = true;
                    Event::RunError(RunErrorEvent {
                        base: BaseEvent::default(),
                        message: err.to_string(),
                        code: Some(PROTOCOL_VIOLATION_CODE.into()),
                    })
                }
            };
            future::ready(Some(out))
        },
    )
}
```

Update `lib.rs`:

```rust
pub mod agent;
pub mod emitter;
pub mod encoder;
pub mod error;
pub mod pipeline;
pub mod verify;

pub use ag_ui_protocol as protocol;
pub use agent::{Agent, RunOutcome};
pub use emitter::EventEmitter;
pub use encoder::{AGUI_PROTO_MEDIA_TYPE, EventEncoder, SSE_CONTENT_TYPE};
pub use error::AgentError;
pub use pipeline::{PROTOCOL_VIOLATION_CODE, run_agent};
pub use verify::{EventVerifier, VerifyError};
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p ag-ui-server` → PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/ag-ui-server
git commit -m "feat(server): Agent trait, EventEmitter, framed and verified run pipeline"
```

---

### Task 8: Emitter ergonomics + state-delta helper

**Files:**
- Modify: `crates/ag-ui-server/src/emitter.rs`
- Create: `crates/ag-ui-server/src/state.rs`
- Modify: `crates/ag-ui-server/src/lib.rs` (add `pub mod state; pub use state::diff_states;`)
- Test: inline `#[cfg(test)]` in both files + append to `tests/pipeline.rs`

**Interfaces:**
- Consumes: `EventEmitter` (Task 7), event structs (Task 3).
- Produces (all methods async, all return `Result<_, AgentError>`):
  - `EventEmitter::send_text(&self, text) -> String` (message id) — full start/content/end triple with a fresh UUID.
  - `EventEmitter::start_text_message(&self) -> TextMessageHandle`; handle has `message_id: String`, `content(&self, delta)`, `end(self)`.
  - `EventEmitter::start_tool_call(&self, name) -> ToolCallHandle`; handle has `tool_call_id: String`, `args(&self, delta)`, `end(self)`.
  - `EventEmitter::tool_result(&self, tool_call_id, content) -> String` (message id).
  - `EventEmitter::state_snapshot(&self, state: Value)`, `state_delta(&self, patch: Vec<Value>)`, `messages_snapshot(&self, Vec<Message>)`, `custom(&self, name, value)`, `step_started(&self, name)`, `step_finished(&self, name)`.
  - `state::diff_states(old: &Value, new: &Value) -> Vec<Value>` (RFC 6902 patch ops).

- [ ] **Step 1: Write the failing tests** (append to `tests/pipeline.rs`)

```rust
#[tokio::test]
async fn emitter_helpers_produce_wellformed_sequences() {
    struct HelperAgent;
    impl Agent for HelperAgent {
        async fn run(&self, _i: RunAgentInput, emitter: EventEmitter) -> Result<RunOutcome, AgentError> {
            let msg = emitter.start_text_message().await?;
            msg.content("thinking...").await?;
            msg.end().await?;

            let call = emitter.start_tool_call("get_weather").await?;
            call.args("{\"city\":\"Taipei\"}").await?;
            let tool_call_id = call.tool_call_id.clone();
            call.end().await?;
            emitter.tool_result(&tool_call_id, "sunny").await?;

            emitter.state_snapshot(serde_json::json!({ "counter": 1 })).await?;
            emitter.state_delta(ag_ui_server::diff_states(
                &serde_json::json!({ "counter": 1 }),
                &serde_json::json!({ "counter": 2 }),
            )).await?;
            Ok(RunOutcome::success())
        }
    }

    let events: Vec<Event> = run_agent(Arc::new(HelperAgent), input()).collect().await;
    // The verifier is in the pipeline: a well-formed helper sequence must
    // reach RUN_FINISHED (not be truncated by RUN_ERROR).
    assert!(matches!(events.last().unwrap(), Event::RunFinished(_)));
    assert!(events.iter().any(|e| matches!(e, Event::ToolCallResult(r) if r.content == "sunny")));
    assert!(events.iter().any(|e| matches!(e, Event::StateDelta(d)
        if d.delta == vec![serde_json::json!({ "op": "replace", "path": "/counter", "value": 2 })])));
}
```

And in `state.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn diff_produces_rfc6902_ops() {
        let ops = diff_states(&json!({ "a": 1, "b": "x" }), &json!({ "a": 2, "b": "x" }));
        assert_eq!(ops, vec![json!({ "op": "replace", "path": "/a", "value": 2 })]);
    }

    #[test]
    fn identical_states_diff_to_empty() {
        assert!(diff_states(&json!({ "a": 1 }), &json!({ "a": 1 })).is_empty());
    }
}
```

- [ ] **Step 2: Run to verify failure, then implement**

`src/state.rs`:

```rust
//! JSON Patch (RFC 6902) helpers for `STATE_DELTA` events.

use serde_json::Value;

/// Compute the RFC 6902 patch that transforms `old` into `new`,
/// as the op list a `StateDeltaEvent.delta` expects.
pub fn diff_states(old: &Value, new: &Value) -> Vec<Value> {
    match serde_json::to_value(json_patch::diff(old, new)) {
        Ok(Value::Array(ops)) => ops,
        _ => Vec::new(),
    }
}
```

Extend `src/emitter.rs` (append to the existing `impl EventEmitter` and add the handles):

```rust
use ag_ui_protocol::{
    BaseEvent, CustomEvent, Message, MessagesSnapshotEvent, StateDeltaEvent, StateSnapshotEvent,
    StepFinishedEvent, StepStartedEvent, TextMessageContentEvent, TextMessageEndEvent,
    TextMessageStartEvent, TextMessageRole, ToolCallArgsEvent, ToolCallEndEvent,
    ToolCallResultEvent, ToolCallStartEvent, ToolResultRole,
};
use serde_json::Value;
use uuid::Uuid;

impl EventEmitter {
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
        Ok(TextMessageHandle { emitter: self.clone(), message_id })
    }

    /// Begin a streamed tool call.
    pub async fn start_tool_call(&self, name: impl Into<String>) -> Result<ToolCallHandle, AgentError> {
        let tool_call_id = Uuid::new_v4().to_string();
        self.emit(ToolCallStartEvent {
            base: BaseEvent::default(),
            tool_call_id: tool_call_id.clone(),
            tool_call_name: name.into(),
            parent_message_id: None,
        })
        .await?;
        Ok(ToolCallHandle { emitter: self.clone(), tool_call_id })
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
        self.emit(StateSnapshotEvent { base: BaseEvent::default(), snapshot }).await
    }

    /// Apply an RFC 6902 patch to the shared state (see [`crate::diff_states`]).
    pub async fn state_delta(&self, delta: Vec<Value>) -> Result<(), AgentError> {
        self.emit(StateDeltaEvent { base: BaseEvent::default(), delta }).await
    }

    /// Replace the conversation history.
    pub async fn messages_snapshot(&self, messages: Vec<Message>) -> Result<(), AgentError> {
        self.emit(MessagesSnapshotEvent { base: BaseEvent::default(), messages }).await
    }

    /// Emit an application-defined custom event.
    pub async fn custom(&self, name: impl Into<String>, value: Value) -> Result<(), AgentError> {
        self.emit(CustomEvent { base: BaseEvent::default(), name: name.into(), value }).await
    }

    /// Mark a named step as started.
    pub async fn step_started(&self, name: impl Into<String>) -> Result<(), AgentError> {
        self.emit(StepStartedEvent { base: BaseEvent::default(), step_name: name.into() }).await
    }

    /// Mark a named step as finished.
    pub async fn step_finished(&self, name: impl Into<String>) -> Result<(), AgentError> {
        self.emit(StepFinishedEvent { base: BaseEvent::default(), step_name: name.into() }).await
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
```

Also export the handles from `lib.rs`: `pub use emitter::{EventEmitter, TextMessageHandle, ToolCallHandle};`.

Thinking, reasoning, and activity events have no sugar — agents emit those structs directly via `emit()`. That is deliberate; add helpers only when a real agent repeats the same boilerplate three times.

- [ ] **Step 3: Run tests to verify they pass**

Run: `cargo test -p ag-ui-server` → PASS.

- [ ] **Step 4: Commit**

```bash
git add crates/ag-ui-server
git commit -m "feat(server): emitter helpers and RFC 6902 state diff"
```

---

### Task 9: Axum integration

**Files:**
- Modify: `crates/ag-ui-server/Cargo.toml` (add feature)
- Create: `crates/ag-ui-server/src/axum.rs`
- Modify: `crates/ag-ui-server/src/lib.rs`
- Test: `crates/ag-ui-server/tests/axum_router.rs`

**Interfaces:**
- Consumes: `Agent`, `run_agent` (Task 7).
- Produces: `ag_ui_server::axum::agent_router<A: Agent>(agent: A) -> axum::Router` — mounts `POST /` accepting `Json<RunAgentInput>` and responding with a keep-alive SSE stream.

- [ ] **Step 1: Add the feature and dev-deps**

```bash
cd crates/ag-ui-server
cargo add axum --optional
cargo add --dev tower --features util
cargo add --dev http-body-util
```

In `Cargo.toml`:

```toml
[features]
default = []
axum = ["dep:axum"]
```

In `lib.rs` add:

```rust
#[cfg(feature = "axum")]
pub mod axum;
```

- [ ] **Step 2: Write the failing integration test**

`crates/ag-ui-server/tests/axum_router.rs`:

```rust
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
    async fn run(&self, _i: RunAgentInput, emitter: EventEmitter) -> Result<RunOutcome, AgentError> {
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
    assert!(response.headers()[header::CONTENT_TYPE]
        .to_str().unwrap()
        .starts_with("text/event-stream"));

    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();

    // Parse every SSE data frame back into typed events.
    let events: Vec<Event> = text
        .split("\n\n")
        .filter_map(|frame| frame.strip_prefix("data: "))
        .map(|json| serde_json::from_str(json).unwrap())
        .collect();

    assert!(matches!(&events[0], Event::RunStarted(e) if e.run_id == "r1"));
    assert!(events.iter().any(|e| matches!(e, Event::TextMessageContent(c) if c.delta == "Hello world!")));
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
```

- [ ] **Step 3: Run to verify failure, then implement**

Run: `cargo test -p ag-ui-server --features axum --test axum_router` — FAIL.

`src/axum.rs`:

```rust
//! Axum integration: mount an [`Agent`] as an SSE endpoint.

use std::convert::Infallible;
use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::routing::post;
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
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p ag-ui-server --all-features` → PASS. Also run `cargo test -p ag-ui-server` (no features) to confirm the crate still builds without axum.

- [ ] **Step 5: Commit**

```bash
git add crates/ag-ui-server
git commit -m "feat(server): axum SSE integration behind feature flag"
```

---

### Task 10: Example server + Docker

**Files:**
- Create: `examples/agentic-chat/Cargo.toml`
- Create: `examples/agentic-chat/src/main.rs`
- Create: `Dockerfile`
- Create: `docker-compose.yml`

**Interfaces:**
- Consumes: everything public from Tasks 7–9.
- Produces: a runnable binary on `0.0.0.0:8000` mirroring `references/ag-ui/integrations/server-starter` — usable as the target for the official AG-UI Dojo client.

- [ ] **Step 1: Create the example crate**

```bash
mkdir -p examples/agentic-chat/src
cd examples/agentic-chat
cargo init --name agentic-chat
cargo add ag-ui-server --path ../../crates/ag-ui-server --features axum
cargo add axum
cargo add tokio --features full
cargo add serde_json
```

`examples/agentic-chat/src/main.rs`:

```rust
//! Minimal AG-UI server: streams a word-by-word reply to the latest user message.
//! Mirrors `references/ag-ui/integrations/server-starter`.

use std::time::Duration;

use ag_ui_server::axum::agent_router;
use ag_ui_server::protocol::{Message, RunAgentInput, UserContent};
use ag_ui_server::{Agent, AgentError, EventEmitter, RunOutcome};

struct EchoAgent;

impl Agent for EchoAgent {
    async fn run(&self, input: RunAgentInput, emitter: EventEmitter) -> Result<RunOutcome, AgentError> {
        let user_text = input
            .messages
            .iter()
            .rev()
            .find_map(|m| match m {
                Message::User(u) => match &u.content {
                    UserContent::Text(t) => Some(t.clone()),
                    UserContent::Parts(_) => Some("(multimodal message)".to_string()),
                },
                _ => None,
            })
            .unwrap_or_else(|| "nothing".to_string());

        let msg = emitter.start_text_message().await?;
        for word in format!("You said: {user_text}").split_inclusive(' ') {
            msg.content(word).await?;
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        msg.end().await?;
        Ok(RunOutcome::success())
    }
}

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8000);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.unwrap();
    println!("AG-UI agent listening on http://0.0.0.0:{port}");
    axum::serve(listener, agent_router(EchoAgent)).await.unwrap();
}
```

- [ ] **Step 2: Verify by hand**

Run: `cargo run -p agentic-chat` then in another shell:

```bash
curl -sN -X POST http://localhost:8000/ \
  -H 'Content-Type: application/json' -H 'Accept: text/event-stream' \
  -d '{"threadId":"t1","runId":"r1","state":null,"messages":[{"id":"u1","role":"user","content":"hi"}],"tools":[],"context":[],"forwardedProps":{}}'
```

Expected output: `data: {"type":"RUN_STARTED",...}` … `TEXT_MESSAGE_START` … multiple `TEXT_MESSAGE_CONTENT` frames … `data: {"type":"RUN_FINISHED",...}`. Stop the server.

- [ ] **Step 3: Add Docker packaging**

`Dockerfile`:

```dockerfile
FROM rust:1 AS build
WORKDIR /app
COPY . .
RUN cargo build --release -p agentic-chat

FROM debian:bookworm-slim
COPY --from=build /app/target/release/agentic-chat /usr/local/bin/agentic-chat
EXPOSE 8000
CMD ["agentic-chat"]
```

`docker-compose.yml`:

```yaml
services:
  agentic-chat:
    build: .
    ports:
      - "8000:8000"
```

Run: `docker compose up --build` and repeat the curl check above. Stop it.

- [ ] **Step 4: Commit**

```bash
git add examples Dockerfile docker-compose.yml Cargo.toml
git commit -m "feat(example): agentic-chat server with Docker packaging"
```

---

### Task 11: README + CI

**Files:**
- Create: `README.md`
- Create: `.github/workflows/ci.yml`

**Interfaces:**
- Consumes: the whole workspace.
- Produces: green CI on push; a README with quickstart.

- [ ] **Step 1: Write the CI workflow**

`.github/workflows/ci.yml`:

```yaml
name: CI
on:
  push:
    branches: [main]
  pull_request:

jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
      - uses: Swatinem/rust-cache@v2
      - run: cargo fmt --all --check
      - run: cargo clippy --workspace --all-features -- -D warnings
      - run: cargo test --workspace --all-features
      - run: cargo test -p ag-ui-server   # verify no-default-features build path
```

- [ ] **Step 2: Write the README**

`README.md` must contain: one-paragraph description ("Server-side Rust implementation of the AG-UI protocol"); crate table (`ag-ui-protocol` = wire types, `ag-ui-server` = runtime + axum feature); a quickstart that is exactly the `EchoAgent` example from Task 10 condensed (implement `Agent`, call `agent_router`, serve); the curl smoke-test command from Task 10 Step 2; a "Protocol coverage" section stating all 33 events / 7 message roles / interrupts / capabilities are implemented and protobuf transport is not (SSE only, like the official Python SDK); Docker instructions (`docker compose up --build`); license note.

- [ ] **Step 3: Verify everything locally the way CI will**

Run: `cargo fmt --all --check && cargo clippy --workspace --all-features -- -D warnings && cargo test --workspace --all-features`
Expected: all green.

- [ ] **Step 4: Commit**

```bash
git add README.md .github
git commit -m "docs: README and GitHub Actions CI"
```

---

## Self-Review Notes (already applied)

- Spec coverage: all 33 events (Task 3 test enumerates the tags), 7 message roles + multimodal (Task 1), interrupts + resume (Tasks 2, 3, 7), capabilities (Task 4), SSE encoding + endpoint contract (Tasks 5, 9), event-ordering verification (Task 6), state deltas (Task 8), canonical example parity (Task 10). Protobuf/WebSocket/client-side/middleware are explicitly out of scope with re-entry points documented.
- Type consistency: `TextMessageRole` (Tasks 1→3→8), `BaseEvent`/`Event` (Task 3 → everywhere), `AgentError::{msg,with_code,code}` (Task 5 → 7), `EventVerifier::check` (Task 6 → 7), `EventEmitter::emit` (Task 7 → 8), `run_agent(Arc<A>, RunAgentInput)` (Task 7 → 9), `diff_states` (Task 8 test uses `ag_ui_server::diff_states` re-export — Task 8 adds it to `lib.rs`).
- Known judgment calls an implementer may hit: (1) serde `rename_all_fields` requires a recent serde — `cargo add serde` gets it; (2) the Task 3 superset-payload test may need per-tag payloads (note included in-task); (3) `IdentityCapabilities.r#type` needs an explicit `#[serde(rename = "type")]`.
