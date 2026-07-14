# AG-UI Protocol — State Management

Source: https://docs.ag-ui.com/concepts/state

## Overview

State management is a core feature of AG-UI enabling real-time synchronization
between agents and frontend applications. State is a structured data object
that:

1. Persists across interactions with an agent
2. Can be accessed by both the agent and the frontend
3. Updates in real-time as the interaction progresses
4. Provides context for decision-making on both sides

## Shared State Architecture

```
Frontend App ──── reads/writes ────► Shared State ◄──── reads/writes ──── Agent Backend
                                          │
                          STATE_SNAPSHOT / STATE_DELTA events
```

- **Agents** read the application's current state to make informed decisions
- **Frontends** observe and react to changes in the agent's internal state
- **Both** sides can modify the state, creating a collaborative workflow

---

## State Synchronization Methods

### State Snapshots (`STATE_SNAPSHOT`)

Delivers a complete representation of the agent's current state.

```typescript
interface StateSnapshotEvent {
  type: EventType.STATE_SNAPSHOT
  snapshot: any   // complete state object
}
```

When to use snapshots:
- At the **beginning** of an interaction to establish initial state
- After connection **interruptions** to re-synchronize
- When **major state changes** require a complete refresh
- To establish a new baseline for future delta updates

**Behavior:** Frontends MUST replace their entire existing state model with the
snapshot contents — do NOT merge with previous state.

### State Deltas (`STATE_DELTA`)

Delivers incremental updates using RFC 6902 JSON Patch operations.

```typescript
interface StateDeltaEvent {
  type: EventType.STATE_DELTA
  delta: JsonPatchOperation[]
}
```

When to use deltas:
- **Frequent small updates** during streaming interactions
- **Large state objects** where most properties remain unchanged
- **High-frequency updates** that would be inefficient to send as full snapshots

**Behavior:** Apply patches sequentially. On detected inconsistency, request
a fresh `STATE_SNAPSHOT`.

---

## JSON Patch Format (RFC 6902)

```typescript
interface JsonPatchOperation {
  op: "add" | "remove" | "replace" | "move" | "copy" | "test"
  path: string   // JSON Pointer (RFC 6901), e.g. "/user/name"
  value?: any    // for add, replace
  from?: string  // for move, copy
}
```

### Common Operations

```json
// Add a value
{ "op": "add", "path": "/user/preferences", "value": { "theme": "dark" } }

// Replace a value
{ "op": "replace", "path": "/conversation_state", "value": "paused" }

// Remove a value
{ "op": "remove", "path": "/temporary_data" }

// Move a value
{ "op": "move", "path": "/completed_items", "from": "/pending_items/0" }

// Verify a value (test — fails patch if value doesn't match)
{ "op": "test", "path": "/version", "value": 42 }
```

---

## State Processing Implementation

Reference implementation using `fast-json-patch`:

```typescript
case EventType.STATE_DELTA: {
  const { delta } = event as StateDeltaEvent;
  try {
    // Apply JSON Patch operations without mutating the original
    const result = applyPatch(state, delta, true, false);
    state = result.newDocument;
    return emitUpdate({ state });
  } catch (error) {
    console.warn(
      `Failed to apply state patch:\n` +
      `State: ${JSON.stringify(state)}\n` +
      `Patch: ${JSON.stringify(delta)}\n` +
      `Error: ${error}`
    );
    return emitNoUpdate();
  }
}
```

**Implementation guarantees:**
- Patches are applied atomically (all or none)
- The original state is not mutated during application
- Errors are caught and handled gracefully

---

## Human-in-the-Loop Collaboration

The shared state system enables human-in-the-loop workflows:

1. **Real-time visibility** — Users observe the agent's thought process
2. **Contextual awareness** — Agent accesses user actions and preferences
3. **Collaborative decision-making** — Both sides contribute to evolving state
4. **Feedback loops** — Humans correct or guide the agent via state

**Example — agent proposes an action via state:**
```json
{
  "proposal": {
    "action": "send_email",
    "recipient": "client@example.com",
    "content": "Draft email content..."
  }
}
```

The frontend displays the proposal; the user approves, rejects, or modifies
it before execution.

---

## RunAgentInput State Field

State is passed into every agent run via `RunAgentInput`:

```typescript
type RunAgentInput = {
  threadId: string
  runId: string
  state: any        // Current state of the agent
  messages: Message[]
  tools: Tool[]
  context: Context[]
  forwardedProps: any
  resume?: ResumeItem[]  // for interrupt resumption
}
```

The agent receives the frontend's current state on every run and can both read
it and emit updates back via `STATE_SNAPSHOT` / `STATE_DELTA` events.

---

## Best Practices

| Practice | Reason |
|----------|--------|
| Use snapshots sparingly | Full snapshots should only be sent when necessary |
| Prefer deltas for incremental changes | Minimizes data transfer |
| Structure state to support partial updates | Reduces patch complexity |
| Handle state conflicts | Implement strategies for concurrent updates |
| Include error recovery | Provide mechanisms to resynchronize on inconsistency |
| Avoid sensitive data in shared state | State is visible to both sides |
