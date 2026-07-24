# AG-UI Protocol — Serialization

Source: https://docs.ag-ui.com/concepts/serialization

## Overview

Serialization provides a standard way to persist and restore the event stream
driving an agent-UI session. A serialized stream enables:

- **Restore** — Rebuild chat history and UI state after reloads or reconnects
- **Attach** — Connect to a running agent and continue receiving events
- **Branch** — Create alternative histories (time travel) from any prior run
- **Compact** — Reduce stored history size without losing meaning

---

## Core Concepts

### Stream Serialization

Convert the full event history to/from a portable representation (JSON) for
storage in databases, files, or logs.

```typescript
// Serialize
const serialized = JSON.stringify(events)
await storage.save(threadId, serialized)

// Restore and compact
const restored: BaseEvent[] = JSON.parse(await storage.load(threadId))
const compacted = compactEvents(restored)
```

### Event Compaction

Reduce verbose streams to semantically equivalent snapshots while preserving
observable behavior.

```typescript
declare function compactEvents(events: BaseEvent[]): BaseEvent[]
```

### Run Lineage

Track branches of conversation using `parentRunId`, forming a git-like
append-only log. Enables time travel and alternative paths.

---

## RunStarted Extended Fields

The `RunStarted` event includes two optional fields that enable lineage and
input capture:

```typescript
type RunStartedEvent = BaseEvent & {
  type: EventType.RUN_STARTED
  threadId: string
  runId: string
  parentRunId?: string    // parent for branching/time travel within the same thread
  input?: RunAgentInput   // exact agent input for this run (may omit prior messages)
}
```

---

## Compaction Rules

| Source events | Compacted to |
|---------------|-------------|
| `TEXT_MESSAGE_START` + `TEXT_MESSAGE_CONTENT`(s) + `TEXT_MESSAGE_END` | Single entry in `MESSAGES_SNAPSHOT` with concatenated content |
| Multiple adjacent `TEXT_MESSAGE_CONTENT` for same message | Single content string |
| `TOOL_CALL_START` + `TOOL_CALL_ARGS`(s) + `TOOL_CALL_END` | Compact tool call record |
| Consecutive `STATE_DELTA` events | Single `STATE_SNAPSHOT` with the final merged state |
| Superseded `STATE_SNAPSHOT` events | Discard all but the most recent |
| `RunStarted.input.messages` already in history | Remove duplicates |

**Before compaction:**
```json
[
  { "type": "TEXT_MESSAGE_START",   "messageId": "msg1", "role": "user" },
  { "type": "TEXT_MESSAGE_CONTENT", "messageId": "msg1", "delta": "Hello " },
  { "type": "TEXT_MESSAGE_CONTENT", "messageId": "msg1", "delta": "world" },
  { "type": "TEXT_MESSAGE_END",     "messageId": "msg1" },
  { "type": "STATE_DELTA", "patch": { "op": "add",     "path": "/foo", "value": 1 } },
  { "type": "STATE_DELTA", "patch": { "op": "replace", "path": "/foo", "value": 2 } }
]
```

**After compaction:**
```json
[
  {
    "type": "MESSAGES_SNAPSHOT",
    "messages": [{ "id": "msg1", "role": "user", "content": "Hello world" }]
  },
  {
    "type": "STATE_SNAPSHOT",
    "state": { "foo": 2 }
  }
]
```

---

## Branching and Time Travel

Setting `parentRunId` creates a git-like branch in the event log:

```json
// Original run
{
  "type": "RUN_STARTED",
  "threadId": "thread1",
  "runId": "run1",
  "input": { "messages": [{ "role": "user", "content": "Tell me about Paris" }] }
}

// Branch from run1 (alternative path)
{
  "type": "RUN_STARTED",
  "threadId": "thread1",
  "runId": "run2",
  "parentRunId": "run1",
  "input": { "messages": [{ "role": "user", "content": "Actually, tell me about London" }] }
}
```

**Properties:**
- Multiple branches can coexist in the same serialized log
- History is immutable and append-only
- Deterministic time travel to any point in history

---

## Normalized Input

On subsequent runs, omit messages already present in the event history to avoid
duplication. `compactEvents()` normalizes this automatically.

```json
// First run — includes full message
{
  "type": "RUN_STARTED",
  "runId": "run1",
  "input": { "messages": [{ "id": "msg1", "role": "user", "content": "Hello" }] }
}

// Second run — omits already-present message
{
  "type": "RUN_STARTED",
  "runId": "run2",
  "input": { "messages": [{ "id": "msg2", "role": "user", "content": "How are you?" }] }
  // msg1 is omitted — it already exists in the stored stream
}
```

---

## Implementation Notes

| Concern | Recommendation |
|---------|---------------|
| Storage format | Append-only; prefer incremental writes |
| Compression | Consider gzip/zstd for long histories |
| Indexing | Index by `threadId`, `runId`, and timestamp for fast retrieval |
| SDK helpers | Provide `compactEvents()` and `(de)serialize()` utilities |
| Consistency | Apply compaction before replay to minimize processing |
