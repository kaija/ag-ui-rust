# AG-UI Protocol — Events

Source: https://docs.ag-ui.com/concepts/events  
Source: https://docs.ag-ui.com/sdk/js/core/events

## Overview

Events are the fundamental units of communication between agents and frontends.
All communication in AG-UI is based on typed events transmitted as a stream.

## EventType Enum (Complete)

```typescript
enum EventType {
  // Lifecycle
  RUN_STARTED               = "RUN_STARTED",
  RUN_FINISHED              = "RUN_FINISHED",
  RUN_ERROR                 = "RUN_ERROR",
  STEP_STARTED              = "STEP_STARTED",
  STEP_FINISHED             = "STEP_FINISHED",

  // Text Messages
  TEXT_MESSAGE_START        = "TEXT_MESSAGE_START",
  TEXT_MESSAGE_CONTENT      = "TEXT_MESSAGE_CONTENT",
  TEXT_MESSAGE_END          = "TEXT_MESSAGE_END",
  TEXT_MESSAGE_CHUNK        = "TEXT_MESSAGE_CHUNK",   // convenience, expands to Start→Content→End

  // Tool Calls
  TOOL_CALL_START           = "TOOL_CALL_START",
  TOOL_CALL_ARGS            = "TOOL_CALL_ARGS",
  TOOL_CALL_END             = "TOOL_CALL_END",
  TOOL_CALL_RESULT          = "TOOL_CALL_RESULT",
  TOOL_CALL_CHUNK           = "TOOL_CALL_CHUNK",      // convenience, expands to Start→Args→End

  // State Management
  STATE_SNAPSHOT            = "STATE_SNAPSHOT",
  STATE_DELTA               = "STATE_DELTA",
  MESSAGES_SNAPSHOT         = "MESSAGES_SNAPSHOT",

  // Activity
  ACTIVITY_SNAPSHOT         = "ACTIVITY_SNAPSHOT",
  ACTIVITY_DELTA            = "ACTIVITY_DELTA",

  // Reasoning
  REASONING_START           = "REASONING_START",
  REASONING_MESSAGE_START   = "REASONING_MESSAGE_START",
  REASONING_MESSAGE_CONTENT = "REASONING_MESSAGE_CONTENT",
  REASONING_MESSAGE_END     = "REASONING_MESSAGE_END",
  REASONING_MESSAGE_CHUNK   = "REASONING_MESSAGE_CHUNK", // convenience
  REASONING_END             = "REASONING_END",
  REASONING_ENCRYPTED_VALUE = "REASONING_ENCRYPTED_VALUE",

  // Special
  RAW                       = "RAW",
  CUSTOM                    = "CUSTOM",
}
```

## BaseEvent

All events inherit from `BaseEvent`:

```typescript
type BaseEvent = {
  type: EventType   // Discriminator field
  timestamp?: number
  rawEvent?: any    // Original event data if this event was transformed
}
```

| Property | Type | Required | Description |
|----------|------|----------|-------------|
| `type` | `EventType` | ✅ | Discriminator field identifying the event kind |
| `timestamp` | `number` | ❌ | Unix ms timestamp when the event was created |
| `rawEvent` | `any` | ❌ | Original event data if transformed from external format |

---

## Lifecycle Events

Lifecycle events represent the boundaries and progress of an agent run.

**Mandatory pair**: every run MUST begin with `RUN_STARTED` and end with either
`RUN_FINISHED` or `RUN_ERROR`. Step events are optional.

### RunStartedEvent

Signals the start of an agent run. Must be the first event emitted.

```typescript
type RunStartedEvent = BaseEvent & {
  type: EventType.RUN_STARTED
  threadId: string
  runId: string
  parentRunId?: string   // Lineage pointer for branching/time travel
  input?: RunAgentInput  // Exact agent input for this run (may omit prior messages)
}
```

| Property | Required | Description |
|----------|----------|-------------|
| `threadId` | ✅ | ID of the conversation thread |
| `runId` | ✅ | Unique ID of this agent run |
| `parentRunId` | ❌ | Refers to a prior run in the same thread — git-like branching |
| `input` | ❌ | Exact payload sent to the agent; `compactEvents()` will normalize |

### RunFinishedEvent

Signals the end of an agent run (success or interrupt).

```typescript
type RunFinishedOutcome =
  | { type: "success" }
  | { type: "interrupt"; interrupts: Interrupt[] }

type RunFinishedEvent = BaseEvent & {
  type: EventType.RUN_FINISHED
  threadId: string
  runId: string
  result?: any              // Free-form completion payload (back-compat)
  outcome?: RunFinishedOutcome
}
```

| `outcome` value | Meaning |
|-----------------|---------|
| omitted | Legacy producer; treated as normal completion |
| `{ type: "success" }` | Run completed normally |
| `{ type: "interrupt", interrupts: [...] }` | Run paused for human input |

### RunErrorEvent

Signals an unrecoverable error. No further events will be emitted for this run.

```typescript
type RunErrorEvent = BaseEvent & {
  type: EventType.RUN_ERROR
  message: string
  code?: string
}
```

### StepStartedEvent

Signals the start of a named step within a run. Optional but recommended for
complex operations.

```typescript
type StepStartedEvent = BaseEvent & {
  type: EventType.STEP_STARTED
  stepName: string
}
```

### StepFinishedEvent

Signals the completion of a named step. `stepName` MUST match the corresponding
`StepStarted`.

```typescript
type StepFinishedEvent = BaseEvent & {
  type: EventType.STEP_FINISHED
  stepName: string
}
```

---

## Text Message Events

Text message events follow a streaming **Start → Content… → End** pattern.

Frontends MUST concatenate `delta` chunks in received order to reconstruct the
complete message. The `messageId` links all events for the same message.

### TextMessageStartEvent

Initializes a new message. The frontend should prepare a message bubble.

```typescript
type TextMessageStartEvent = BaseEvent & {
  type: EventType.TEXT_MESSAGE_START
  messageId: string
  role: "developer" | "system" | "assistant" | "user" | "tool"
}
```

### TextMessageContentEvent

Delivers an incremental chunk of text. Each `delta` is non-empty.

```typescript
type TextMessageContentEvent = BaseEvent & {
  type: EventType.TEXT_MESSAGE_CONTENT
  messageId: string
  delta: string   // non-empty
}
```

### TextMessageEndEvent

Marks the message as complete. Triggers UI finalization (scroll, hide loader).

```typescript
type TextMessageEndEvent = BaseEvent & {
  type: EventType.TEXT_MESSAGE_END
  messageId: string
}
```

### TextMessageChunkEvent _(convenience)_

Expands automatically to `Start → Content → End`. Use when emitting individual
chunks is simpler than managing the full lifecycle.

```typescript
type TextMessageChunkEvent = BaseEvent & {
  type: EventType.TEXT_MESSAGE_CHUNK
  messageId?: string  // required on the first chunk
  role?: "developer" | "system" | "assistant" | "user"
  delta?: string
}
```

**Rules:**
- First chunk for a message MUST include `messageId`. `role` defaults to
  `"assistant"` when omitted.
- `TextMessageEnd` is emitted automatically when the stream switches to a new
  `messageId` or when the stream completes.

---

## Tool Call Events

Tool call events follow a streaming **Start → Args… → End** pattern, with an
optional separate **Result** event after execution.

### ToolCallStartEvent

Indicates the agent is invoking a tool.

```typescript
type ToolCallStartEvent = BaseEvent & {
  type: EventType.TOOL_CALL_START
  toolCallId: string
  toolCallName: string
  parentMessageId?: string  // links to the assistant message that triggered this call
}
```

### ToolCallArgsEvent

Streams JSON argument fragments. Concatenate `delta` chunks to get the complete
JSON arguments object.

```typescript
type ToolCallArgsEvent = BaseEvent & {
  type: EventType.TOOL_CALL_ARGS
  toolCallId: string
  delta: string  // JSON fragment
}
```

### ToolCallEndEvent

All arguments have been transmitted.

```typescript
type ToolCallEndEvent = BaseEvent & {
  type: EventType.TOOL_CALL_END
  toolCallId: string
}
```

### ToolCallResultEvent

Delivers the complete output of a tool execution. Unlike the args stream, the
result is delivered as one complete unit.

```typescript
type ToolCallResultEvent = BaseEvent & {
  type: EventType.TOOL_CALL_RESULT
  messageId: string       // conversation message this result belongs to
  toolCallId: string      // matches the ToolCallStart
  content: string         // result/output from the tool
  role?: "tool"
}
```

### ToolCallChunkEvent _(convenience)_

Expands automatically to `Start → Args → End`.

```typescript
type ToolCallChunkEvent = BaseEvent & {
  type: EventType.TOOL_CALL_CHUNK
  toolCallId?: string      // required on first chunk
  toolCallName?: string    // required on first chunk
  parentMessageId?: string
  delta?: string           // JSON fragment
}
```

---

## State Management Events

State events use the **Snapshot → Delta** pattern to synchronize agent state
with the frontend efficiently.

### StateSnapshotEvent

Complete state replacement. Frontends MUST replace their entire state model
with this payload (not merge it).

```typescript
type StateSnapshotEvent = BaseEvent & {
  type: EventType.STATE_SNAPSHOT
  snapshot: any  // complete state object
}
```

### StateDeltaEvent

Incremental state update using RFC 6902 JSON Patch operations. Apply operations
sequentially. On inconsistency, request a fresh `StateSnapshot`.

```typescript
type StateDeltaEvent = BaseEvent & {
  type: EventType.STATE_DELTA
  delta: JsonPatchOperation[]
}

interface JsonPatchOperation {
  op: "add" | "remove" | "replace" | "move" | "copy" | "test"
  path: string   // JSON Pointer (RFC 6901)
  value?: any    // for add, replace
  from?: string  // for move, copy
}
```

### MessagesSnapshotEvent

Complete conversation history. Establishes or refreshes the chat transcript.

```typescript
type MessagesSnapshotEvent = BaseEvent & {
  type: EventType.MESSAGES_SNAPSHOT
  messages: Message[]
}
```

---

## Activity Events

Activity events expose structured, in-progress activity updates that occur
between chat messages (plans, search progress, scraping status, etc.).
They follow the same **Snapshot → Delta** pattern as state events.

Activity messages are **frontend-only** and are NEVER forwarded to the agent
model. They exist purely to drive UI.

### ActivitySnapshotEvent

Delivers a complete snapshot of an activity message. Frontends create or
replace the target `ActivityMessage`.

```typescript
type ActivitySnapshotEvent = BaseEvent & {
  type: EventType.ACTIVITY_SNAPSHOT
  messageId: string           // target ActivityMessage ID
  activityType: string        // e.g. "PLAN", "SEARCH", "SCRAPE"
  content: Record<string, any>
  replace?: boolean           // default true; if false, ignore when message already exists
}
```

### ActivityDeltaEvent

Applies RFC 6902 JSON Patch operations to an existing activity message.

```typescript
type ActivityDeltaEvent = BaseEvent & {
  type: EventType.ACTIVITY_DELTA
  messageId: string
  activityType: string
  patch: JsonPatchOperation[]
}
```

---

## Special Events

### RawEvent

Passes through events from external systems without modification.

```typescript
type RawEvent = BaseEvent & {
  type: EventType.RAW
  event: any       // original event data
  source?: string  // identifies the originating system
}
```

### CustomEvent

Extension mechanism for application-specific events not covered by standard
types. Teams must document custom events for consistent implementation.

```typescript
type CustomEvent = BaseEvent & {
  type: EventType.CUSTOM
  name: string    // application-defined type identifier
  value: any      // application-defined payload
}
```

---

## Reasoning Events

Reasoning events support LLM chain-of-thought visibility while maintaining
privacy. See [08-reasoning.md](./08-reasoning.md) for full details.

### ReasoningStartEvent

Marks the beginning of a reasoning phase.

```typescript
type ReasoningStartEvent = BaseEvent & {
  type: EventType.REASONING_START
  messageId: string  // unique ID for this reasoning context
}
```

### ReasoningMessageStartEvent

Begins a streaming reasoning message (visible to client).

```typescript
type ReasoningMessageStartEvent = BaseEvent & {
  type: EventType.REASONING_MESSAGE_START
  messageId: string
  role: "reasoning"
}
```

### ReasoningMessageContentEvent

Delivers an incremental chunk of visible reasoning content.

```typescript
type ReasoningMessageContentEvent = BaseEvent & {
  type: EventType.REASONING_MESSAGE_CONTENT
  messageId: string
  delta: string  // non-empty
}
```

### ReasoningMessageEndEvent

Signals the visible reasoning message is complete.

```typescript
type ReasoningMessageEndEvent = BaseEvent & {
  type: EventType.REASONING_MESSAGE_END
  messageId: string
}
```

### ReasoningMessageChunkEvent _(convenience)_

Auto-manages reasoning message lifecycle (same pattern as TextMessageChunk).

```typescript
type ReasoningMessageChunkEvent = BaseEvent & {
  type: EventType.REASONING_MESSAGE_CHUNK
  messageId: string
  delta: string  // empty string closes the message
}
```

### ReasoningEndEvent

Marks completion of the reasoning phase. No further reasoning events with this
`messageId` should be expected.

```typescript
type ReasoningEndEvent = BaseEvent & {
  type: EventType.REASONING_END
  messageId: string
}
```

### ReasoningEncryptedValueEvent

Attaches an opaque encrypted chain-of-thought blob to a message or tool call.
The client stores and forwards the blob without being able to decrypt it.

```typescript
type ReasoningEncryptedValueEvent = BaseEvent & {
  type: EventType.REASONING_ENCRYPTED_VALUE
  subtype: "message" | "tool-call"
  entityId: string          // ID of the message or tool call
  encryptedValue: string    // opaque encrypted blob
}
```

---

## Deprecated Events

The `THINKING_*` events are replaced by `REASONING_*` events:

| Deprecated | Replacement |
|------------|-------------|
| `THINKING_START` | `REASONING_START` |
| `THINKING_END` | `REASONING_END` |
| `THINKING_TEXT_MESSAGE_START` | `REASONING_MESSAGE_START` |
| `THINKING_TEXT_MESSAGE_CONTENT` | `REASONING_MESSAGE_CONTENT` |
| `THINKING_TEXT_MESSAGE_END` | `REASONING_MESSAGE_END` |

---

## Event Flow Patterns

### Start–Content–End Pattern
Used for streaming content (text messages, tool calls, reasoning messages):
```
Start → Content → Content → … → End
```

### Snapshot–Delta Pattern
Used for state and activity synchronization:
```
Snapshot (full baseline) → Delta → Delta → … → [new Snapshot if needed]
```

### Lifecycle Pattern
Used for monitoring agent and step execution:
```
RunStarted → [StepStarted → StepFinished]* → RunFinished | RunError
```

## Implementation Requirements

- Events MUST be processed in the order they are received.
- Events with the same ID (e.g., `messageId`, `toolCallId`) belong to the same
  logical stream.
- Implementations SHOULD be resilient to out-of-order delivery.
- Custom events SHOULD follow the established patterns for consistency.
- `RUN_STARTED` and (`RUN_FINISHED` xor `RUN_ERROR`) are MANDATORY per run.
