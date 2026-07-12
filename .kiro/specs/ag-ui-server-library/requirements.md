# Requirements Document

## Introduction

This document specifies the formal requirements for the AG-UI Rust Server Library — two Rust crates (`ag-ui-protocol` and `ag-ui-server`) implementing the complete server side of the AG-UI (Agent-User Interaction) protocol. The library enables Rust-based agent servers to communicate with any standard AG-UI client via Server-Sent Events, with full wire compatibility to the official TypeScript and Python SDKs.

## Glossary

- **Protocol_Crate**: The `ag-ui-protocol` Rust library crate providing pure-data serde types for the AG-UI wire format.
- **Server_Crate**: The `ag-ui-server` Rust library crate providing the runtime (Agent trait, EventEmitter, pipeline, verifier, encoder, Axum integration).
- **Event**: A single protocol message in the AG-UI event stream, discriminated by a `"type"` field.
- **Message**: A conversation message within a run, discriminated by a `"role"` field.
- **RunAgentInput**: The JSON payload a client POSTs to initiate an agent run.
- **EventEmitter**: The channel handle agents use to stream events to clients.
- **EventVerifier**: A state machine validating that events follow protocol ordering rules.
- **EventEncoder**: A component that serializes events into SSE frame format.
- **Pipeline**: The `run_agent()` function orchestrating lifecycle framing, verification, and streaming.
- **Agent_Trait**: The `Agent` trait that user code implements to handle runs.
- **SSE**: Server-Sent Events, the HTTP streaming format (`text/event-stream`).
- **Wire_Format**: The exact JSON serialization conventions required for cross-SDK compatibility.
- **Axum_Router**: The feature-gated HTTP router integration for the Axum web framework.

## Requirements

### Requirement 1: Wire Format Serialization

**User Story:** As a library consumer, I want all protocol types to serialize/deserialize with exact wire-format conventions, so that my Rust agent is compatible with any AG-UI client built on the TypeScript or Python SDKs.

#### Acceptance Criteria

1. THE Protocol_Crate SHALL serialize all struct field names in camelCase (e.g., `threadId`, `toolCallId`, `forwardedProps`)
2. THE Protocol_Crate SHALL serialize the Event discriminator `"type"` field in SCREAMING_SNAKE_CASE (e.g., `"TEXT_MESSAGE_START"`, `"RUN_FINISHED"`)
3. THE Protocol_Crate SHALL serialize the Message discriminator `"role"` field in lowercase (e.g., `"assistant"`, `"user"`, `"tool"`)
4. WHEN an Option field is None, THE Protocol_Crate SHALL omit that field from serialized JSON (never emit `null`)
5. WHEN deserializing JSON that contains unknown fields with valid JSON values, THE Protocol_Crate SHALL ignore those fields without error
6. WHEN deserializing JSON that is malformed (invalid JSON syntax), THE Protocol_Crate SHALL return a deserialization error regardless of whether the malformation is in a known or unknown field

### Requirement 2: Message Types

**User Story:** As a library consumer, I want the full set of 7 message roles with correct structure, so that I can represent any conversation history in a run.

#### Acceptance Criteria

1. THE Protocol_Crate SHALL define a Message enum with exactly 7 variants: Developer, System, Assistant, User, Tool, Activity, and Reasoning
2. THE Protocol_Crate SHALL discriminate Message variants using an internally-tagged `"role"` field with lowercase values
3. WHEN a UserMessage contains plain text content, THE Protocol_Crate SHALL serialize the `content` field as a JSON string
4. WHEN a UserMessage contains multimodal content, THE Protocol_Crate SHALL serialize the `content` field as a JSON array of typed parts (text, image, audio, video, document, binary)
5. WHEN an AssistantMessage carries tool calls, THE Protocol_Crate SHALL serialize each ToolCall with `id`, `type` (value `"function"`), and a `function` object containing `name` and `arguments`
6. FOR ALL valid Message values, serializing to JSON and deserializing back SHALL produce an equal value (round-trip property)

### Requirement 3: RunAgentInput Deserialization

**User Story:** As a library consumer, I want RunAgentInput to deserialize leniently from client payloads, so that my agent handles both minimal and fully-populated requests without errors.

#### Acceptance Criteria

1. THE Protocol_Crate SHALL require only `threadId` and `runId` as mandatory fields in RunAgentInput deserialization
2. WHEN optional fields (`state`, `messages`, `tools`, `context`, `forwardedProps`, `resume`) are absent from the JSON, THE Protocol_Crate SHALL use default values (null for state/forwardedProps, empty arrays for collections, None for resume)
3. WHEN the JSON payload contains fields not defined in RunAgentInput, THE Protocol_Crate SHALL ignore them without error
4. THE Protocol_Crate SHALL serialize RunAgentInput field names in camelCase (`threadId`, `runId`, `parentRunId`, `forwardedProps`)
5. FOR ALL valid RunAgentInput values, serializing to JSON and deserializing back SHALL produce an equal value (round-trip property)

### Requirement 4: Event Vocabulary

**User Story:** As a library consumer, I want all 33 protocol events to be available as typed structs, so that I can emit any event the protocol supports.

#### Acceptance Criteria

1. THE Protocol_Crate SHALL define an Event enum with at least 33 variants covering: lifecycle (RunStarted, RunFinished, RunError, StepStarted, StepFinished), text messages (TextMessageStart, TextMessageContent, TextMessageEnd, TextMessageChunk), thinking (ThinkingTextMessageStart, ThinkingTextMessageContent, ThinkingTextMessageEnd, ThinkingStart, ThinkingEnd), tool calls (ToolCallStart, ToolCallArgs, ToolCallEnd, ToolCallChunk, ToolCallResult), state (StateSnapshot, StateDelta, MessagesSnapshot), activity (ActivitySnapshot, ActivityDelta), reasoning (ReasoningStart, ReasoningMessageStart, ReasoningMessageContent, ReasoningMessageEnd, ReasoningMessageChunk, ReasoningEnd, ReasoningEncryptedValue), and passthrough (Raw, Custom)
2. THE Protocol_Crate SHALL allow additional event variants to be added in future protocol versions without breaking existing deserialization
3. THE Protocol_Crate SHALL discriminate Event variants using an internally-tagged `"type"` field with SCREAMING_SNAKE_CASE values
4. THE Protocol_Crate SHALL flatten BaseEvent fields (timestamp, rawEvent) into each event struct during serialization
5. WHEN a RunFinishedEvent carries an interrupt outcome, THE Protocol_Crate SHALL serialize it as `"outcome": {"type": "interrupt", "interrupts": [...]}` with the interrupt array containing Interrupt objects
6. FOR ALL valid Event values, serializing to JSON and deserializing back SHALL produce an equal value (round-trip property)

### Requirement 5: Agent Capabilities Descriptor

**User Story:** As a library consumer, I want to declare my agent's capabilities, so that clients can discover supported features.

#### Acceptance Criteria

1. THE Protocol_Crate SHALL define an AgentCapabilities struct with 11 optional category fields: identity, transport, tools, output, state, multiAgent, reasoning, multimodal, execution, humanInTheLoop, and custom
2. WHEN a capability category is None, THE Protocol_Crate SHALL omit it from serialized JSON
3. WHEN a field within a capability category is None, THE Protocol_Crate SHALL omit it from serialized JSON
4. THE Protocol_Crate SHALL serialize all capability field names in camelCase (e.g., `humanInTheLoop`, `documentationUrl`, `parallelCalls`)

### Requirement 6: SSE Event Encoder

**User Story:** As a library consumer, I want events encoded as SSE frames with the exact format expected by AG-UI clients, so that any conforming client can parse my event stream.

#### Acceptance Criteria

1. THE EventEncoder SHALL produce output in the exact format `data: {json}\n\n` for each event
2. THE EventEncoder SHALL report its content type as `"text/event-stream"`
3. WHEN encoding an event, THE EventEncoder SHALL serialize the event to compact JSON (no pretty-printing, no trailing whitespace within the JSON)
4. FOR ALL valid Event values, the JSON portion within an SSE frame produced by EventEncoder SHALL deserialize back to an equal Event value

### Requirement 7: Event Verifier

**User Story:** As a library consumer, I want an event verifier that enforces protocol ordering rules, so that my agent cannot accidentally produce invalid event sequences.

#### Acceptance Criteria

1. WHEN the first event in a stream is not RUN_STARTED, THE EventVerifier SHALL return a VerifyError
2. WHEN a TEXT_MESSAGE_CONTENT or TEXT_MESSAGE_END event is received without a prior TEXT_MESSAGE_START with matching messageId, THE EventVerifier SHALL return a VerifyError
3. WHEN a TOOL_CALL_ARGS or TOOL_CALL_END event is received without a prior TOOL_CALL_START with matching toolCallId, THE EventVerifier SHALL return a VerifyError
4. WHEN a RUN_FINISHED event is received while text messages or tool calls remain open (started but not ended), THE EventVerifier SHALL return a VerifyError
5. WHEN any event is received after a RUN_ERROR event, THE EventVerifier SHALL return a VerifyError
6. WHEN a RUN_STARTED event is received after a RUN_FINISHED event, THE EventVerifier SHALL reset its state and accept the event (sequential runs), bypassing normal ordering constraints that apply to other events
7. WHEN a THINKING_END event is received without a prior THINKING_START, THE EventVerifier SHALL return a VerifyError
8. WHEN an event sequence follows all protocol ordering rules (proper start/end pairing, lifecycle framing), THE EventVerifier SHALL accept every event without error

### Requirement 8: Agent Trait

**User Story:** As a library consumer, I want an ergonomic Agent trait to implement, so that I can focus on my agent logic without worrying about protocol mechanics.

#### Acceptance Criteria

1. THE Server_Crate SHALL define an Agent trait with a `run` method accepting RunAgentInput and EventEmitter, returning `Result<RunOutcome, AgentError>`
2. THE Agent_Trait SHALL provide an optional `capabilities` method with a default implementation returning None
3. THE Agent_Trait SHALL require implementors to be Send + Sync + 'static
4. THE Server_Crate SHALL define RunOutcome with variants: `Success { result: Option<Value> }` and `Interrupt(Vec<Interrupt>)`

### Requirement 9: EventEmitter

**User Story:** As an agent implementor, I want an ergonomic EventEmitter with typed helper methods, so that I can stream events without manually constructing event structs.

#### Acceptance Criteria

1. THE EventEmitter SHALL provide an `emit` method that accepts any type implementing `Into<Event>` and sends it through the channel
2. THE EventEmitter SHALL provide a `send_text` convenience method that emits a complete text message triple (TextMessageStart, TextMessageContent, TextMessageEnd) and returns the generated message ID
3. THE EventEmitter SHALL provide a `start_text_message` method returning a TextMessageHandle for incremental content streaming
4. THE EventEmitter SHALL provide a `start_tool_call` method returning a ToolCallHandle for incremental argument streaming
5. THE EventEmitter SHALL provide `state_snapshot`, `state_delta`, and `messages_snapshot` convenience methods
6. WHEN the receiving end of the channel is dropped (client disconnects), THE EventEmitter SHALL return `AgentError::ClientDisconnected` from subsequent emit calls
7. THE EventEmitter SHALL auto-generate UUIDs for message and tool-call IDs

### Requirement 10: Run Pipeline

**User Story:** As a library consumer, I want the pipeline to handle all lifecycle framing automatically, so that my agent cannot forget RUN_STARTED or emit it twice.

#### Acceptance Criteria

1. THE Pipeline SHALL emit a RUN_STARTED event before invoking the agent's `run` method
2. WHEN the agent returns `Ok(RunOutcome::Success{..})`, THE Pipeline SHALL emit a RUN_FINISHED event with no interrupt outcome
3. WHEN the agent returns `Ok(RunOutcome::Interrupt(interrupts))`, THE Pipeline SHALL emit a RUN_FINISHED event with an interrupt outcome containing the interrupts
4. WHEN the agent returns `Err(AgentError::Failed{message, code})`, THE Pipeline SHALL emit a RUN_ERROR event with the provided message and code
5. THE Pipeline SHALL pass all agent-emitted events through the EventVerifier
6. WHEN the EventVerifier produces a VerifyError, THE Pipeline SHALL replace the offending event with a terminal RUN_ERROR event containing code `"AGUI_PROTOCOL_VIOLATION"` and terminate the stream, overriding any agent outcome
7. THE Pipeline SHALL return a `Stream<Item = Event>` that begins producing events immediately (agent runs on a spawned tokio task)

### Requirement 11: Axum Integration

**User Story:** As a library consumer, I want a ready-to-use Axum router, so that I can mount my agent at an HTTP endpoint with minimal boilerplate.

#### Acceptance Criteria

1. THE Axum_Router SHALL be gated behind a Cargo feature named `"axum"`
2. THE Axum_Router SHALL accept an Agent implementation and produce an `axum::Router` mounting a POST handler at `/`
3. WHEN a valid RunAgentInput JSON body is received, THE Axum_Router SHALL invoke the pipeline and stream the response as SSE with content type `text/event-stream`
4. WHEN the request body fails JSON deserialization into RunAgentInput, THE Axum_Router SHALL return HTTP status 422 (Unprocessable Entity) without starting an event stream
5. WHEN no request body is provided, THE Axum_Router SHALL allow the event stream to start (only explicit deserialization failures block streaming)
6. THE Axum_Router SHALL configure SSE keep-alive to prevent connection timeouts during long-running agent operations

### Requirement 12: State Diff Helper

**User Story:** As an agent implementor, I want a helper to compute JSON Patch diffs between state values, so that I can emit efficient state deltas.

#### Acceptance Criteria

1. THE Server_Crate SHALL provide a `diff_states` function accepting two JSON Values (old state, new state) and returning a Vec of JSON Patch operations (RFC 6902)
2. FOR ALL pairs of JSON values `old` and `new`, applying `diff_states(old, new)` as a JSON Patch to `old` SHALL produce `new`
