# Implementation Plan: AG-UI Rust Server Library

## Overview

Two Rust library crates implementing the full server side of the AG-UI protocol: `ag-ui-protocol` (pure-data serde types for 33 events, 7 message roles, multimodal content, capabilities, run inputs) and `ag-ui-server` (Agent trait, EventEmitter, run pipeline with framing + verification, SSE encoder, feature-gated Axum router). Wire-compatible with the official TypeScript and Python SDKs.

Implementation language: Rust (edition 2024, latest stable toolchain).

## Tasks

- [x] 1. Workspace scaffold and message types
  - [x] 1.1 Create workspace root Cargo.toml with resolver "3", members `["crates/*", "examples/*"]`, and workspace.package (edition 2024, MIT license)
    - Create `crates/ag-ui-protocol/Cargo.toml` inheriting workspace fields, with deps: serde (features = derive), serde_json
    - Create `crates/ag-ui-protocol/src/lib.rs` with module declarations and re-exports
    - _Requirements: 1.1, 1.2, 1.3, 1.4, 1.5_
  - [x] 1.2 Implement `crates/ag-ui-protocol/src/message.rs` with all 7 message roles
    - Define: Role enum (7 variants, lowercase serde), TextMessageRole enum, FunctionCall, ToolCallType, ToolCall, InputContentSource (Data/Url tagged), InputContent (5 media types + Binary, tagged by "type"), UserContent (untagged: String or Parts), DeveloperMessage, SystemMessage, AssistantMessage, UserMessage, ToolMessage, ActivityMessage, ReasoningMessage, Message enum (internally tagged on "role")
    - All Option fields get `#[serde(skip_serializing_if = "Option::is_none")]`
    - All structs use `#[serde(rename_all = "camelCase")]`
    - Implement `Message::role()` and `Message::id()` accessor methods
    - _Requirements: 2.1, 2.2, 2.3, 2.4, 2.5, 1.1, 1.3, 1.4_
  - [x] 1.3 Write wire-format tests in `crates/ag-ui-protocol/tests/wire.rs`
    - Test: message serialization matches reference SDK JSON (camelCase, role tag, Option omission)
    - Test: round-trip (serialize → deserialize → equal)
    - Test: multimodal user content (text + image parts) round-trips
    - _Requirements: 2.6, 1.1, 1.3, 1.4_
  - [x] 1.4 Write property test for message round-trip
    - **Property 1: Serialization Round-Trip for Messages**
    - **Validates: Requirements 2.6, 2.2, 2.3, 2.4, 2.5**

- [x] 2. Run input types
  - Depends on: Task 1
  - [x] 2.1 Implement `crates/ag-ui-protocol/src/input.rs`
    - Define: State (type alias for Value), Context, Tool, Interrupt, ResumeStatus, ResumeEntry, RunAgentInput
    - RunAgentInput: only thread_id and run_id required; all other fields default (empty arrays, null, None)
    - All fields camelCase, Options omitted when None
    - Add `pub mod input; pub use input::*;` to lib.rs
    - _Requirements: 3.1, 3.2, 3.3, 3.4, 1.1, 1.4_
  - [x] 2.2 Write wire-format tests for RunAgentInput (append to tests/wire.rs)
    - Test: canonical client payload parses correctly (full payload with resume array)
    - Test: minimal payload (only threadId + runId) parses with defaults
    - Test: unknown fields are silently ignored
    - _Requirements: 3.1, 3.2, 3.3, 3.5_
  - [x] 2.3 Write property test for RunAgentInput round-trip
    - **Property 3: Serialization Round-Trip for RunAgentInput**
    - **Validates: Requirements 3.5, 3.1, 3.2**

- [x] 3. Full event vocabulary (33 events)
  - Depends on: Tasks 1, 2
  - [x] 3.1 Implement `crates/ag-ui-protocol/src/events.rs` with all 33 event structs
    - Define: BaseEvent (timestamp, rawEvent — flattened into each struct), RunFinishedOutcome (tagged Success/Interrupt), ReasoningRole, ToolResultRole, ReasoningEncryptedValueSubtype
    - Define all 33 event structs: RunStarted, RunFinished, RunError, StepStarted, StepFinished, TextMessageStart/Content/End/Chunk, ThinkingTextMessageStart/Content/End, ThinkingStart/End, ToolCallStart/Args/End/Chunk/Result, StateSnapshot, StateDelta, MessagesSnapshot, ActivitySnapshot, ActivityDelta, ReasoningStart/MessageStart/MessageContent/MessageEnd/MessageChunk/End/EncryptedValue, Raw, Custom
    - Define Event enum with `#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]`
    - Implement `From<XEvent> for Event` via macro for all 33 structs
    - Add `pub mod events; pub use events::*;` to lib.rs
    - _Requirements: 4.1, 4.2, 4.3, 4.4, 4.5, 1.2, 1.4_
  - [x] 3.2 Write wire-format tests for events (append to tests/wire.rs)
    - Test: representative events serialize/deserialize matching reference SDK JSON
    - Test: all 33 event type tags deserialize without error
    - Test: RunFinished with interrupt outcome serializes correctly
    - Test: BaseEvent fields (timestamp, rawEvent) flatten into event JSON
    - _Requirements: 4.3, 4.5, 4.6_
  - [x] 3.3 Write property test for event round-trip
    - **Property 2: Serialization Round-Trip for Events**
    - **Validates: Requirements 4.6, 4.3, 4.4, 4.5**

- [x] 4. Agent capabilities descriptor
  - Depends on: Task 1 (uses Tool type from Task 2, but can be implemented in parallel with Task 3)
  - [x] 4.1 Implement `crates/ag-ui-protocol/src/capabilities.rs`
    - Define all 11 capability category structs: IdentityCapabilities, TransportCapabilities, ToolsCapabilities, OutputCapabilities, StateCapabilities, MultiAgentCapabilities, ReasoningCapabilities, MultimodalInputCapabilities, MultimodalOutputCapabilities, MultimodalCapabilities, ExecutionCapabilities, HumanInTheLoopCapabilities, SubAgentInfo
    - Define AgentCapabilities struct with 11 optional category fields + custom
    - All fields Optional with skip_serializing_if, all camelCase
    - Handle `IdentityCapabilities.type` field via `#[serde(rename = "type")]` on the raw identifier
    - Add `pub mod capabilities; pub use capabilities::*;` to lib.rs
    - _Requirements: 5.1, 5.2, 5.3, 5.4, 1.1, 1.4_
  - [x] 4.2 Write inline tests for capabilities serialization
    - Test: sparse capabilities serialize only present fields in camelCase
    - Test: None categories omitted entirely from JSON output
    - _Requirements: 5.2, 5.3, 5.4_

- [x] 5. SSE event encoder
  - Depends on: Task 3
  - [x] 5.1 Create `crates/ag-ui-server/` crate scaffold
    - Create Cargo.toml with deps: ag-ui-protocol (path), serde_json, thiserror, uuid (features = v4), serde (features = derive), futures-util, tokio-stream, json-patch, tokio (features = sync, rt, macros, time)
    - Create `src/lib.rs` with module declarations and re-exports, including `pub use ag_ui_protocol as protocol`
    - _Requirements: 8.3_
  - [x] 5.2 Implement `crates/ag-ui-server/src/error.rs`
    - Define AgentError enum: ClientDisconnected, Failed { message, code }
    - Add constructors: `msg(impl Into<String>)`, `with_code(msg, code)`
    - Add accessor: `code() -> Option<String>`
    - _Requirements: 8.1, 10.4_
  - [x] 5.3 Implement `crates/ag-ui-server/src/encoder.rs`
    - Define EventEncoder with `new(accept: Option<&str>)`, `content_type() -> &'static str`, `encode(&self, &Event) -> String`
    - Output format: `data: {compact_json}\n\n`
    - Content type: `text/event-stream`
    - Export constants: SSE_CONTENT_TYPE, AGUI_PROTO_MEDIA_TYPE
    - _Requirements: 6.1, 6.2, 6.3_
  - [x] 5.4 Write inline tests for encoder
    - Test: exact SSE frame format matches `data: {json}\n\n`
    - Test: content type is "text/event-stream"
    - Test: JSON is compact (no pretty-printing)
    - _Requirements: 6.1, 6.2, 6.3, 6.4_
  - [x] 5.5 Write property test for SSE frame round-trip
    - **Property 10: SSE Frame Format Round-Trip**
    - **Validates: Requirements 6.1, 6.3, 6.4**

- [x] 6. Event sequence verifier
  - Depends on: Task 3
  - [x] 6.1 Implement `crates/ag-ui-server/src/verify.rs`
    - Define VerifyError (Display + Error), EventVerifier (Default) with `check(&mut self, &Event) -> Result<(), VerifyError>`
    - Port rules from `references/ag-ui/sdks/typescript/packages/client/src/verify/verify.ts`:
      - First event must be RUN_STARTED (or RUN_ERROR)
      - No events after RUN_ERROR (terminal)
      - After RUN_FINISHED: only RUN_STARTED (resets state) or RUN_ERROR
      - RUN_STARTED while run active = error
      - Text messages: start registers messageId, content/end require active, end deactivates
      - Tool calls: same discipline keyed by toolCallId
      - Steps: same discipline keyed by stepName
      - RUN_FINISHED with open messages/tool calls/steps = error
      - Thinking: start/end toggle flag, thinking text messages require flag
      - Chunks, state, activity, reasoning, raw, custom: allowed anywhere in a run
    - Add `pub mod verify; pub use verify::{EventVerifier, VerifyError};` to lib.rs
    - _Requirements: 7.1, 7.2, 7.3, 7.4, 7.5, 7.6, 7.7, 7.8_
  - [x] 6.2 Write inline tests for verifier
    - Test: happy path sequence passes (started → text start/end → finished)
    - Test: first event must be RUN_STARTED
    - Test: content without start fails
    - Test: finish with open message fails
    - Test: sequential runs reset state
    - Test: no events after RUN_ERROR
    - Test: RUN_STARTED during active run fails
    - Test: thinking end without start fails
    - _Requirements: 7.1, 7.2, 7.3, 7.4, 7.5, 7.6, 7.7, 7.8_
  - [x] 6.3 Write property tests for verifier
    - **Property 8: Verifier Accepts All Valid Sequences**
    - **Property 9: Verifier Rejects Invalid Sequences**
    - **Validates: Requirements 7.1, 7.2, 7.3, 7.4, 7.5, 7.7, 7.8**

- [x] 7. Checkpoint - Ensure all protocol types and core server components pass
  - Depends on: Tasks 1–6
  - Run `cargo fmt --all --check && cargo clippy --workspace --all-features -- -D warnings && cargo test --workspace`
  - Ensure all tests pass, ask the user if questions arise.

- [x] 8. Agent trait, EventEmitter, and run pipeline
  - Depends on: Tasks 3, 5, 6 (uses Event, AgentError, EventVerifier)
  - [x] 8.1 Implement `crates/ag-ui-server/src/agent.rs`
    - Define RunOutcome enum: Success { result: Option<Value> }, Interrupt(Vec<Interrupt>)
    - Add constructors: `RunOutcome::success()`, `RunOutcome::with_result(Value)`
    - Define Agent trait: `run(&self, RunAgentInput, EventEmitter) -> impl Future<Output = Result<RunOutcome, AgentError>> + Send` + `capabilities(&self) -> Option<AgentCapabilities>` with default None
    - Agent requires: Send + Sync + 'static
    - _Requirements: 8.1, 8.2, 8.3, 8.4_
  - [x] 8.2 Implement `crates/ag-ui-server/src/emitter.rs`
    - Define EventEmitter wrapping mpsc::Sender<Event>
    - Implement `emit(&self, impl Into<Event>) -> Result<(), AgentError>` — returns ClientDisconnected on closed channel
    - _Requirements: 9.1, 9.6_
  - [x] 8.3 Implement `crates/ag-ui-server/src/pipeline.rs`
    - Define `run_agent<A: Agent>(agent: Arc<A>, input: RunAgentInput) -> impl Stream<Item = Event>`
    - Pipeline: spawn tokio task, emit RUN_STARTED, call agent.run(), emit RUN_FINISHED (with outcome) or RUN_ERROR (from AgentError)
    - Wrap stream with EventVerifier via scan combinator: on VerifyError, emit terminal RUN_ERROR with code "AGUI_PROTOCOL_VIOLATION" and kill stream
    - Export PROTOCOL_VIOLATION_CODE constant
    - _Requirements: 10.1, 10.2, 10.3, 10.4, 10.5, 10.6, 10.7_
  - [x] 8.4 Write integration tests in `crates/ag-ui-server/tests/pipeline.rs`
    - Test: HelloAgent run is framed with RUN_STARTED and RUN_FINISHED
    - Test: FailingAgent error becomes RUN_ERROR event
    - Test: MisbehavingAgent (content without start) gets truncated with AGUI_PROTOCOL_VIOLATION
    - Test: InterruptingAgent outcome reaches RUN_FINISHED with interrupt
    - _Requirements: 10.1, 10.2, 10.3, 10.4, 10.6_
  - [x] 8.5 Write property tests for run pipeline
    - **Property 7: Run Framing Invariant**
    - **Property 12: Protocol Violation Terminates Stream**
    - **Validates: Requirements 10.1, 10.2, 10.3, 10.4, 10.6**

- [x] 9. EventEmitter ergonomics and state diff helper
  - Depends on: Task 8
  - [x] 9.1 Extend EventEmitter with typed helper methods
    - `send_text(text) -> Result<String, AgentError>` — emits full TextMessage triple, returns message ID
    - `start_text_message() -> Result<TextMessageHandle, AgentError>` — returns handle with `content(delta)` and `end(self)` methods
    - `start_tool_call(name) -> Result<ToolCallHandle, AgentError>` — returns handle with `args(delta)` and `end(self)` methods
    - `tool_result(tool_call_id, content) -> Result<String, AgentError>` — emits ToolCallResult
    - `state_snapshot(Value)`, `state_delta(Vec<Value>)`, `messages_snapshot(Vec<Message>)`, `custom(name, value)`, `step_started(name)`, `step_finished(name)`
    - Auto-generate UUIDs for message and tool-call IDs
    - Export TextMessageHandle and ToolCallHandle from lib.rs
    - _Requirements: 9.1, 9.2, 9.3, 9.4, 9.5, 9.6, 9.7_
  - [x] 9.2 Implement `crates/ag-ui-server/src/state.rs`
    - Define `diff_states(old: &Value, new: &Value) -> Vec<Value>` using json_patch::diff
    - Convert Patch to Vec<Value> (RFC 6902 operation list)
    - Add `pub mod state; pub use state::diff_states;` to lib.rs
    - _Requirements: 12.1, 12.2_
  - [x] 9.3 Write tests for emitter helpers and state diff
    - Test: emitter helpers produce well-formed sequences (verifier in pipeline accepts them)
    - Test: diff produces RFC 6902 ops
    - Test: identical states diff to empty
    - _Requirements: 9.2, 9.3, 9.4, 9.5, 12.1, 12.2_
  - [x] 9.4 Write property test for state diff round-trip
    - **Property 11: State Diff Round-Trip**
    - **Validates: Requirements 12.2**

- [x] 10. Axum integration
  - Depends on: Task 8 (uses Agent, run_agent)
  - [x] 10.1 Add axum feature to `crates/ag-ui-server/Cargo.toml`
    - Add `axum` as optional dependency
    - Define `[features] default = [] axum = ["dep:axum"]`
    - Add `#[cfg(feature = "axum")] pub mod axum;` to lib.rs
    - _Requirements: 11.1_
  - [x] 10.2 Implement `crates/ag-ui-server/src/axum.rs`
    - Define `agent_router<A: Agent>(agent: A) -> axum::Router`
    - POST handler: parse Json<RunAgentInput>, call run_agent, stream as Sse response with keep-alive
    - Return 422 on JSON deserialization failure (axum's Json extractor rejection)
    - _Requirements: 11.2, 11.3, 11.4, 11.5, 11.6_
  - [x] 10.3 Write integration test `crates/ag-ui-server/tests/axum_router.rs`
    - Test: POST with valid body streams SSE events (RUN_STARTED through RUN_FINISHED)
    - Test: content-type is text/event-stream
    - Test: malformed input returns 4xx status
    - Add dev-deps: tower (features = util), http-body-util
    - _Requirements: 11.2, 11.3, 11.4_

- [x] 11. Example agentic-chat server and Docker packaging
  - Depends on: Task 10
  - [x] 11.1 Create `examples/agentic-chat/` crate
    - Cargo.toml with deps: ag-ui-server (path, features = axum), axum, tokio (full), serde_json
    - Implement EchoAgent: extracts last user message, streams word-by-word reply via emitter helpers
    - main.rs: binds to 0.0.0.0:PORT (default 8000), serves agent_router(EchoAgent)
    - _Requirements: 11.2, 11.3, 9.2, 9.3_
  - [x] 11.2 Create Dockerfile and docker-compose.yml
    - Multi-stage build: rust:1 builder → debian:bookworm-slim runtime
    - Expose port 8000
    - docker-compose.yml: single service mapping port 8000
  - [x] 11.3 Create `.github/workflows/ci.yml`
    - Jobs: fmt check, clippy (all-features, -D warnings), test (workspace all-features), test (ag-ui-server no-features for feature-gate check)
    - Uses: actions/checkout@v4, dtolnay/rust-toolchain@stable, Swatinem/rust-cache@v2

- [x] 12. Final checkpoint - Ensure all tests pass and workspace is clean
  - Depends on: Tasks 1–11
  - Run `cargo fmt --all --check && cargo clippy --workspace --all-features -- -D warnings && cargo test --workspace --all-features`
  - Verify `cargo test -p ag-ui-server` (no features) builds and passes
  - Ensure all tests pass, ask the user if questions arise.

## Dependency Graph

```
Task 1 (messages)
├── Task 2 (input) ─────────────────┐
│   └── Task 3 (events) ────────────┼── Task 5 (encoder) ──┐
│                                    │                      │
├── Task 4 (capabilities) ──────────┤   Task 6 (verifier) ─┤
│                                    │                      │
│                                    └──────────────────────┼── Task 8 (agent/emitter/pipeline)
│                                                           │        │
│                                                           │        ├── Task 9 (emitter ergonomics + state diff)
│                                                           │        │
│                                                           │        └── Task 10 (axum)
│                                                           │                │
│                                                           │                └── Task 11 (example + CI)
│                                                           │
└── Task 7 (checkpoint) ────────────────────────────────────┘
                                                            Task 12 (final checkpoint)
```

**Parallelizable:**
- Task 4 (capabilities) can run in parallel with Tasks 2 and 3 (only depends on Task 1)
- Task 5 (encoder) and Task 6 (verifier) can run in parallel (both depend on Task 3)
- Task 9 (emitter ergonomics) and Task 10 (axum) can run in parallel (both depend on Task 8)

## Notes

- Tasks marked with `*` are optional property-based tests and can be skipped for faster MVP
- Each task references specific requirements for traceability
- Checkpoints (Tasks 7, 12) ensure incremental validation
- Property tests validate universal correctness properties from the design document
- Unit tests validate specific examples and edge cases via wire-format fixtures
- The plan document at `docs/superpowers/plans/2026-07-12-ag-ui-server-library.md` contains complete source code for each task step — reference it during implementation
- Wire compatibility with the official TypeScript and Python SDKs is non-negotiable; all field naming conventions must be exact
