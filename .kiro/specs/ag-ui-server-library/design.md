# Design Document: AG-UI Rust Server Library

## Overview

This project builds two Rust library crates implementing the full server side of the AG-UI (Agent-User Interaction) protocol. The `ag-ui-protocol` crate provides pure-data types (serde only, no async) for the wire format — all 33 events, 7 message roles, multimodal content, capabilities, and run inputs. The `ag-ui-server` crate builds the server runtime on top: an `Agent` trait users implement, an `EventEmitter` agents write events to, a pipeline that frames every run with `RUN_STARTED`/`RUN_FINISHED`/`RUN_ERROR`, an event-sequence verifier, an SSE encoder, and a feature-gated Axum router.

The library is wire-compatible with the official TypeScript and Python SDKs, uses camelCase JSON fields, SCREAMING_SNAKE_CASE event type discriminators, lowercase role discriminators, and omits None/absent fields (never null). This enables any existing AG-UI client to connect to a Rust-based agent server without modification.

## Architecture

```mermaid
graph TD
    Client[HTTP Client] -->|POST / with RunAgentInput JSON| AxumRouter["axum::agent_router()"]
    AxumRouter -->|Json&lt;RunAgentInput&gt;| Pipeline["run_agent() pipeline"]
    Pipeline -->|spawns tokio task| AgentImpl["User's Agent impl"]
    AgentImpl -->|emitter.emit(event)| Emitter[EventEmitter - mpsc sender]
    Emitter -->|mpsc channel| Verifier[EventVerifier stream adapter]
    Verifier -->|Stream&lt;Item = Event&gt;| Encoder[EventEncoder - SSE frames]
    Encoder -->|text/event-stream| Client

    subgraph "ag-ui-protocol (pure data)"
        Messages[message.rs - 7 roles, multimodal]
        Inputs[input.rs - RunAgentInput, Tool, Context]
        Events[events.rs - 33 event structs + Event enum]
        Capabilities[capabilities.rs - AgentCapabilities]
    end

    subgraph "ag-ui-server (runtime)"
        Pipeline
        AgentTrait[trait Agent]
        Emitter
        Verifier
        Encoder
        AxumRouter
        StateDiff[diff_states - JSON Patch helper]
    end

    Pipeline --> Messages
    Pipeline --> Events
    Pipeline --> Inputs
    AgentTrait --> Capabilities
```

## Sequence Diagrams

### Successful Run

```mermaid
sequenceDiagram
    participant C as Client
    participant R as Axum Router
    participant P as Pipeline (run_agent)
    participant A as Agent impl
    participant E as EventEmitter
    participant V as EventVerifier
    participant S as SSE Stream

    C->>R: POST / {RunAgentInput}
    R->>P: run_agent(agent, input)
    P->>E: emit(RUN_STARTED)
    E->>V: Event
    V->>S: data: {"type":"RUN_STARTED",...}\n\n
    S-->>C: SSE frame
    P->>A: agent.run(input, emitter)
    A->>E: emit(TEXT_MESSAGE_START)
    E->>V: Event
    V->>S: SSE frame
    S-->>C: SSE frame
    A->>E: emit(TEXT_MESSAGE_CONTENT)
    E->>V: Event
    V->>S: SSE frame
    S-->>C: SSE frame
    A->>E: emit(TEXT_MESSAGE_END)
    E->>V: Event
    V->>S: SSE frame
    S-->>C: SSE frame
    A-->>P: Ok(RunOutcome::Success)
    P->>E: emit(RUN_FINISHED)
    E->>V: Event
    V->>S: data: {"type":"RUN_FINISHED",...}\n\n
    S-->>C: SSE frame (stream closes)
```

### Error Run (Agent Failure)

```mermaid
sequenceDiagram
    participant C as Client
    participant P as Pipeline
    participant A as Agent impl
    participant V as EventVerifier
    participant S as SSE Stream

    P->>S: RUN_STARTED
    S-->>C: SSE frame
    P->>A: agent.run(input, emitter)
    A-->>P: Err(AgentError::Failed{message, code})
    P->>V: RUN_ERROR event
    V->>S: data: {"type":"RUN_ERROR","message":"..."}\n\n
    S-->>C: SSE frame (stream closes)
```

### Protocol Violation (Verifier Kills Run)

```mermaid
sequenceDiagram
    participant A as Agent impl
    participant E as EventEmitter
    participant V as EventVerifier
    participant S as SSE Stream
    participant C as Client

    A->>E: emit(TEXT_MESSAGE_CONTENT) without prior START
    E->>V: Event
    V->>V: check() fails: VerifyError
    V->>S: RUN_ERROR {code: "AGUI_PROTOCOL_VIOLATION"}
    S-->>C: SSE frame (stream terminates)
```

## Components and Interfaces

### Component 1: ag-ui-protocol

**Purpose**: Pure-data crate defining all AG-UI wire-format types with serde serialization. No async, no runtime dependencies beyond serde/serde_json.

**Interface**:

```rust
// message.rs - 7 message roles
pub enum Role { Developer, System, Assistant, User, Tool, Activity, Reasoning }
pub enum TextMessageRole { Developer, System, Assistant, User }
pub enum Message {
    Developer(DeveloperMessage),
    System(SystemMessage),
    Assistant(AssistantMessage),
    User(UserMessage),
    Tool(ToolMessage),
    Activity(ActivityMessage),
    Reasoning(ReasoningMessage),
}

// input.rs - run request payload
pub struct RunAgentInput {
    pub thread_id: String,
    pub run_id: String,
    pub parent_run_id: Option<String>,
    pub state: Value,
    pub messages: Vec<Message>,
    pub tools: Vec<Tool>,
    pub context: Vec<Context>,
    pub forwarded_props: Value,
    pub resume: Option<Vec<ResumeEntry>>,
}

// events.rs - 33 events
pub enum Event {
    RunStarted(RunStartedEvent),
    RunFinished(RunFinishedEvent),
    RunError(RunErrorEvent),
    TextMessageStart(TextMessageStartEvent),
    TextMessageContent(TextMessageContentEvent),
    TextMessageEnd(TextMessageEndEvent),
    // ... all 33 variants
}

// capabilities.rs
pub struct AgentCapabilities {
    pub identity: Option<IdentityCapabilities>,
    pub transport: Option<TransportCapabilities>,
    pub tools: Option<ToolsCapabilities>,
    // ... 11 category structs total
}
```

**Responsibilities**:
- Serialize/deserialize all protocol types to/from wire-compatible JSON
- Enforce camelCase field names, SCREAMING_SNAKE_CASE event type discriminators
- Omit None fields (never emit null)
- Ignore unknown fields on deserialization

### Component 2: Agent Trait

**Purpose**: The trait agent authors implement to handle runs.

**Interface**:

```rust
pub trait Agent: Send + Sync + 'static {
    fn run(
        &self,
        input: RunAgentInput,
        emitter: EventEmitter,
    ) -> impl Future<Output = Result<RunOutcome, AgentError>> + Send;

    fn capabilities(&self) -> Option<AgentCapabilities> { None }
}

pub enum RunOutcome {
    Success { result: Option<Value> },
    Interrupt(Vec<Interrupt>),
}
```

**Responsibilities**:
- Define the contract between the runtime and user agent code
- Accept run input and an emitter channel
- Return success/interrupt outcome or error

### Component 3: EventEmitter

**Purpose**: Channel handle agents use to stream protocol events. Wraps an mpsc sender with ergonomic helper methods.

**Interface**:

```rust
pub struct EventEmitter { /* mpsc::Sender<Event> */ }

impl EventEmitter {
    pub async fn emit(&self, event: impl Into<Event>) -> Result<(), AgentError>;
    pub async fn send_text(&self, text: impl Into<String>) -> Result<String, AgentError>;
    pub async fn start_text_message(&self) -> Result<TextMessageHandle, AgentError>;
    pub async fn start_tool_call(&self, name: impl Into<String>) -> Result<ToolCallHandle, AgentError>;
    pub async fn tool_result(&self, tool_call_id: impl Into<String>, content: impl Into<String>) -> Result<String, AgentError>;
    pub async fn state_snapshot(&self, snapshot: Value) -> Result<(), AgentError>;
    pub async fn state_delta(&self, delta: Vec<Value>) -> Result<(), AgentError>;
    pub async fn messages_snapshot(&self, messages: Vec<Message>) -> Result<(), AgentError>;
    pub async fn custom(&self, name: impl Into<String>, value: Value) -> Result<(), AgentError>;
    pub async fn step_started(&self, name: impl Into<String>) -> Result<(), AgentError>;
    pub async fn step_finished(&self, name: impl Into<String>) -> Result<(), AgentError>;
}

pub struct TextMessageHandle { pub message_id: String, /* ... */ }
pub struct ToolCallHandle { pub tool_call_id: String, /* ... */ }
```

**Responsibilities**:
- Provide typed, ergonomic event emission
- Auto-generate UUIDs for message/tool-call IDs
- Handle start/content/end triples via handle types
- Signal `ClientDisconnected` when the receiver is dropped

### Component 4: EventVerifier

**Purpose**: State machine that validates event ordering per the AG-UI protocol rules. Ported from the TypeScript reference implementation.

**Interface**:

```rust
pub struct EventVerifier { /* internal state */ }

impl EventVerifier {
    pub fn check(&mut self, event: &Event) -> Result<(), VerifyError>;
}

pub struct VerifyError(pub String);
```

**Responsibilities**:
- Enforce: first event must be RUN_STARTED
- Track active text messages, tool calls, steps (start/end pairing)
- Reject RUN_FINISHED while entities remain open
- Reject events after RUN_ERROR (terminal)
- Allow sequential runs (RUN_STARTED after RUN_FINISHED resets state)
- Track THINKING_START/END pairing and nested thinking messages

### Component 5: EventEncoder

**Purpose**: Encodes events as SSE frames for HTTP streaming.

**Interface**:

```rust
pub struct EventEncoder;

impl EventEncoder {
    pub fn new(accept: Option<&str>) -> Self;
    pub fn content_type(&self) -> &'static str;
    pub fn encode(&self, event: &Event) -> String;
}
```

**Responsibilities**:
- Produce `data: {json}\n\n` SSE frames
- Content type negotiation (SSE only today; protobuf reserved for future)

### Component 6: Run Pipeline

**Purpose**: Orchestrates a complete agent run: spawns the agent task, frames with lifecycle events, verifies ordering, and produces the output stream.

**Interface**:

```rust
pub fn run_agent<A: Agent>(
    agent: Arc<A>,
    input: RunAgentInput,
) -> impl Stream<Item = Event> + Send + 'static;
```

**Responsibilities**:
- Emit RUN_STARTED before calling agent.run()
- Emit RUN_FINISHED (from RunOutcome) or RUN_ERROR (from AgentError) after
- Pipe all events through EventVerifier
- On protocol violation: replace offending event with terminal RUN_ERROR
- Run agent on a spawned tokio task; pipeline returns immediately with stream

### Component 7: Axum Integration (feature-gated)

**Purpose**: Provides a ready-to-use Axum router mounting an Agent at `POST /`.

**Interface**:

```rust
// Behind #[cfg(feature = "axum")]
pub fn agent_router<A: Agent>(agent: A) -> axum::Router;
```

**Responsibilities**:
- Parse `Json<RunAgentInput>` from request body
- Call run_agent and stream SSE response with keep-alive
- Return 4xx on malformed input

## Data Models

### Message Types

```rust
pub struct DeveloperMessage { pub id: String, pub content: String, pub name: Option<String>, pub encrypted_value: Option<String> }
pub struct SystemMessage { pub id: String, pub content: String, pub name: Option<String>, pub encrypted_value: Option<String> }
pub struct AssistantMessage { pub id: String, pub content: Option<String>, pub name: Option<String>, pub tool_calls: Option<Vec<ToolCall>>, pub encrypted_value: Option<String> }
pub struct UserMessage { pub id: String, pub content: UserContent, pub name: Option<String>, pub encrypted_value: Option<String> }
pub struct ToolMessage { pub id: String, pub content: String, pub tool_call_id: String, pub error: Option<String>, pub encrypted_value: Option<String> }
pub struct ActivityMessage { pub id: String, pub activity_type: String, pub content: Map<String, Value> }
pub struct ReasoningMessage { pub id: String, pub content: String, pub encrypted_value: Option<String> }
```

**Validation Rules**:
- All messages require an `id` field
- Message enum is tagged on `"role"` (lowercase)
- Tool calls within AssistantMessage follow the ToolCall struct shape
- UserContent is untagged: either a plain String or Vec<InputContent>

### RunAgentInput

```rust
pub struct RunAgentInput {
    pub thread_id: String,        // required
    pub run_id: String,           // required
    pub parent_run_id: Option<String>,
    pub state: Value,             // defaults to null
    pub messages: Vec<Message>,   // defaults to empty
    pub tools: Vec<Tool>,         // defaults to empty
    pub context: Vec<Context>,    // defaults to empty
    pub forwarded_props: Value,   // defaults to null
    pub resume: Option<Vec<ResumeEntry>>,
}
```

**Validation Rules**:
- Only thread_id and run_id are strictly required
- All other fields default (lenient deserialization)
- Unknown fields are ignored (serde default behavior)

### Event Discriminator

```rust
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Event { /* 33 variants */ }
```

**Validation Rules**:
- Discriminator field is `"type"` with SCREAMING_SNAKE_CASE values
- BaseEvent fields (timestamp, rawEvent) are flattened into each event struct
- Optional fields use `skip_serializing_if = "Option::is_none"`

## Error Handling

### Error Scenario 1: Agent Returns Error

**Condition**: Agent's `run()` method returns `Err(AgentError::Failed{message, code})`
**Response**: Pipeline emits `RUN_ERROR` event with the message and code, then stream closes
**Recovery**: Client can start a new run

### Error Scenario 2: Client Disconnects Mid-Stream

**Condition**: Client drops the HTTP connection during streaming
**Response**: mpsc channel receiver drops, next `emitter.emit()` returns `AgentError::ClientDisconnected`
**Recovery**: Agent task can handle the error or let it propagate (pipeline already closed)

### Error Scenario 3: Protocol Violation

**Condition**: Agent emits events in invalid order (e.g., TEXT_MESSAGE_CONTENT without prior START)
**Response**: EventVerifier produces VerifyError, pipeline replaces event with `RUN_ERROR{code: "AGUI_PROTOCOL_VIOLATION"}`, stream terminates
**Recovery**: Agent bug needs fixing; client sees the violation error

### Error Scenario 4: Malformed Client Input

**Condition**: POST body fails JSON deserialization into RunAgentInput
**Response**: Axum returns HTTP 422 (Unprocessable Entity) before any SSE streaming begins
**Recovery**: Client fixes request payload

## Testing Strategy

### Unit Testing Approach

- Wire-format tests: serialize/deserialize every type against canonical JSON fixtures from the reference SDKs
- Verifier tests: exercise every rule (happy path, first-event constraint, open-entity constraint, sequential runs, terminal error state)
- Encoder tests: exact SSE frame output matching
- State diff tests: RFC 6902 patch generation

### Property-Based Testing Approach

**Property Test Library**: proptest (Rust)

Property-based tests validate universal correctness properties across many generated inputs, particularly for serialization round-trips and verifier state-machine transitions.

### Integration Testing Approach

- Pipeline tests: full run through `run_agent()` with mock agents (happy, failing, misbehaving)
- Axum router tests: HTTP request → SSE response via tower::ServiceExt, verifying status codes, content types, and parsed event sequences
- Cross-SDK compatibility: parse JSON fixtures produced by the Python/TypeScript SDKs

## Performance Considerations

- mpsc channel buffer size of 64 events balances memory and backpressure
- Events are serialized lazily (only when the SSE frame is consumed by the client)
- No allocations per-event beyond the JSON string itself (EventEncoder is stateless)
- Agents run on spawned tokio tasks, enabling concurrent runs without blocking the router

## Security Considerations

- No authentication built in (compose with Axum middleware layers)
- Input size limits should be enforced via Axum's body size configuration
- `encrypted_value` fields are opaque pass-through; the library never interprets or logs them
- Unknown fields are silently ignored (defensive against injection of unexpected data)

## Dependencies

| Crate | Purpose | Feature-gated |
|-------|---------|---------------|
| serde + serde_json | Serialization | No |
| thiserror | Error derive | No |
| tokio | Async runtime, mpsc, spawn | No |
| tokio-stream | ReceiverStream adapter | No |
| futures-util | Stream combinators | No |
| uuid | Message/tool-call ID generation | No |
| json-patch | RFC 6902 diff for state deltas | No |
| axum | HTTP router + SSE response | Yes (`"axum"` feature) |

## Correctness Properties

*A property is a characteristic or behavior that should hold true across all valid executions of a system — essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

### Property 1: Serialization Round-Trip for Messages

*For any* valid Message value, serializing to JSON and deserializing back SHALL produce an equal value.

**Validates: Requirements 2.6, 2.2, 2.3, 2.4, 2.5**

### Property 2: Serialization Round-Trip for Events

*For any* valid Event value, serializing to JSON and deserializing back SHALL produce an equal value.

**Validates: Requirements 4.6, 4.3, 4.4, 4.5**

### Property 3: Serialization Round-Trip for RunAgentInput

*For any* valid RunAgentInput value, serializing to JSON and deserializing back SHALL produce an equal value.

**Validates: Requirements 3.5, 3.1, 3.2**

### Property 4: Wire Format Field Naming

*For any* serialized protocol struct, all object keys SHALL be camelCase (no underscores), the Event `"type"` field SHALL be SCREAMING_SNAKE_CASE, and the Message `"role"` field SHALL be lowercase.

**Validates: Requirements 1.1, 1.2, 1.3, 3.4, 5.4**

### Property 5: None Fields Are Omitted

*For any* protocol struct with Option fields set to None, the serialized JSON SHALL NOT contain those field keys (never emit null).

**Validates: Requirements 1.4, 5.2, 5.3**

### Property 6: Unknown Fields Tolerance

*For any* valid JSON payload with additional unknown fields appended, deserialization into the corresponding protocol type SHALL succeed and produce the same value as deserializing the payload without the extra fields.

**Validates: Requirements 1.5, 3.3**

### Property 7: Run Framing Invariant

*For any* Agent implementation and valid RunAgentInput, the event stream produced by `run_agent()` SHALL begin with RUN_STARTED and end with either RUN_FINISHED or RUN_ERROR, with no events emitted after the terminal event.

**Validates: Requirements 10.1, 10.2, 10.3, 10.4**

### Property 8: Verifier Accepts All Valid Sequences

*For any* event sequence that follows the protocol ordering rules (proper start/end pairing, lifecycle framing), the EventVerifier SHALL accept every event without error.

**Validates: Requirements 7.8**

### Property 9: Verifier Rejects Invalid Sequences

*For any* event sequence that violates protocol ordering (content without start, finish with open entities, events after terminal error, thinking end without start), the EventVerifier SHALL return a VerifyError.

**Validates: Requirements 7.1, 7.2, 7.3, 7.4, 7.5, 7.7**

### Property 10: SSE Frame Format Round-Trip

*For any* Event, the EventEncoder output SHALL match the pattern `data: {valid_json}\n\n` where the JSON portion is compact (no newlines or indentation) and deserializes back to an equal Event value.

**Validates: Requirements 6.1, 6.3, 6.4**

### Property 11: State Diff Round-Trip

*For any* two JSON values `old` and `new`, applying `diff_states(old, new)` as a JSON Patch to `old` SHALL produce `new`.

**Validates: Requirements 12.2**

### Property 12: Protocol Violation Terminates Stream

*For any* agent that emits events in invalid order, the pipeline SHALL terminate the stream with a RUN_ERROR event containing code `"AGUI_PROTOCOL_VIOLATION"`, overriding any agent outcome.

**Validates: Requirements 10.6, 7.6**
