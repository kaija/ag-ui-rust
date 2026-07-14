# AG-UI Protocol — Interrupts

Source: https://docs.ag-ui.com/concepts/interrupts

## Overview

Agents sometimes need to pause execution to:
- Get human approval before executing a sensitive action
- Request structured input
- Wait on an out-of-band policy decision

AG-UI exposes this as an **interrupt-aware run lifecycle**: the run ends with
an interrupt outcome, and the client starts a new run carrying per-interrupt
responses.

---

## Run Lifecycle with Interrupts

```
Run 1:  RUN_STARTED → ... → STATE_SNAPSHOT → MESSAGES_SNAPSHOT → RUN_FINISHED (outcome: interrupt)
                                                                              │
                                        Client prepares resume payload        │
                                                                              ▼
Run 2:  RUN_STARTED (same threadId, new runId, resume: [...]) → ... → RUN_FINISHED (outcome: success)
```

At the interrupt boundary, the agent MUST emit any state required for resume
via `StateSnapshot` and `MessagesSnapshot` events **before** the `RunFinished`
event that carries the interrupt.

---

## RunFinished Outcomes

```typescript
type RunFinishedOutcome =
  | { type: "success" }
  | { type: "interrupt"; interrupts: Interrupt[] }  // interrupts is non-empty

type RunFinishedEvent = {
  type: "RUN_FINISHED"
  threadId: string
  runId: string
  result?: unknown         // free-form completion payload (back-compat)
  outcome?: RunFinishedOutcome
}
```

| `outcome` | Meaning |
|-----------|---------|
| omitted | Legacy producer; treated as normal completion |
| `{ type: "success" }` | Run completed normally |
| `{ type: "interrupt", interrupts: [...] }` | Run paused for human input |

Old producers that don't set `outcome` remain valid — clients only inspect
`outcome` when they care about the interrupt-aware variant.

---

## The Interrupt Type

```typescript
type Interrupt = {
  id: string                      // Correlation key across interrupt, resume, audit
  reason: string                  // Categorical routing hint (see taxonomy below)
  message?: string                // Human-readable prompt; universal fallback UI
  toolCallId?: string             // Binds interrupt to a prior ToolCall* sequence
  responseSchema?: JsonSchema     // JSON Schema for the expected resume payload
  expiresAt?: string              // ISO-8601 TTL; stale resumes produce RunError
  metadata?: Record<string, any>  // Free-form framework-specific data
}
```

| Field | Required | Purpose |
|-------|----------|---------|
| `id` | ✅ | Correlation key |
| `reason` | ✅ | Categorical routing hint |
| `message` | ❌ | Human-readable prompt — universal UI fallback |
| `toolCallId` | ❌ | Binds to a prior `ToolCall*` sequence |
| `responseSchema` | ❌ | JSON Schema for `resume.payload` |
| `expiresAt` | ❌ | ISO-8601 expiry time |
| `metadata` | ❌ | Framework-specific data (e.g., LangGraph checkpoint ID) |

---

## Reason Taxonomy

`reason` is a required string. Core values are spec-defined; any other string
is a valid extension.

### Core Values

| Value | Semantics | Typical companion fields |
|-------|-----------|--------------------------|
| `tool_call` | Bound to a specific tool call awaiting decision | `toolCallId` MUST be set |
| `input_required` | Agent needs structured input to continue | `responseSchema` SHOULD be set |
| `confirmation` | Free-standing yes/no decision | `responseSchema` optional (boolean default) |

### Custom Reasons

Namespace as `<framework>:<name>`:
- `langgraph:database_modification`
- `mastra:workflow_suspend`

The `core:` prefix is reserved for future spec additions.

**Client routing rule:** For unknown reasons, clients MUST NOT error. Render
from `message`, `responseSchema`, and `metadata`.

---

## Resuming a Run

The next `RunAgentInput` on the same thread carries a `resume` array:

```typescript
type ResumeItem = {
  interruptId: string                    // matches Interrupt.id
  status: "resolved" | "cancelled"
  payload?: any                          // validated against responseSchema
}

type RunAgentInput = {
  // ... existing fields
  resume?: ResumeItem[]
}
```

| `status` | Meaning |
|----------|---------|
| `"resolved"` | User responded; `payload` carries the response |
| `"cancelled"` | User abandoned without meaningful input; `payload` omitted |

> Denials are expressed inside the payload (e.g., `{ approved: false }`),
> not as a separate status.

---

## Contract Rules

1. **Same thread.** Resume requests MUST use the same `threadId` as the
   interrupted run.
2. **Resume linkage.** `resume[].interruptId` MUST reference an `id` from the
   interrupted run's `interrupts[]`. `parentRunId` is orthogonal (branching
   semantics only).
3. **Cover all open interrupts.** A single `resume` array MUST address every
   open interrupt from the interrupted run. Partial resumes are not supported.
4. **Pending interrupts block new input.** If a thread has unresolved
   interrupts, any `RunAgentInput` MUST include a `resume` addressing them.
   Agents receiving non-conforming input MUST emit `RunError`.
5. **Idempotency.** A resume with the same
   `(threadId, interruptId, status, payload)` MUST be safe to replay.
6. **Payload validation.** If an interrupt declares a `responseSchema`, the
   agent MAY validate the `resume.payload` and emit `RunError` on mismatch.
   Clients SHOULD validate before submitting.
7. **Expiry enforcement.** Clients MUST NOT submit a resume past
   `interrupt.expiresAt`. Stale resumes produce `RunError`.
8. **Graceful handling.** Agents SHOULD handle missing/invalid resume payloads
   via `RunError`, not silent failures.

---

## Error Conditions

`RunError` is the sole error event. These interrupt-specific conditions produce it:

- Resume arrives past `interrupt.expiresAt`
- Resume payload fails validation against `responseSchema`
- Resume references an `interruptId` the agent cannot correlate
- Resume fails to address every open interrupt (violates rule 3)
- `RunAgentInput` on a thread with pending interrupts omits `resume` (rule 4)

---

## Tool-Bound Interrupts

When `reason: "tool_call"` and `toolCallId` are set, the tool call and its
resolution span two runs:

1. **Run N** — `ToolCallArgs` (the agent's proposal)
2. **Run N+1** — `RunAgentInput.resume` payload (user decision and optional edits)
3. **Run N+1** — `ToolCallResult` against the original `toolCallId`

The agent does **NOT** re-emit `ToolCallStart/Args/End` in the resumed run —
it goes directly to `ToolCallResult`.

### Approve-with-Edits Schema Pattern

```json
{
  "type": "object",
  "properties": {
    "approved": { "type": "boolean" },
    "editedArgs": {
      "type": "object",
      "description": "Full replacement of tool args. Not merged — full replacement only."
    }
  },
  "required": ["approved"]
}
```

The presence of `editedArgs` in the schema is the **capability signal** that
the client may offer edit UI.

---

## Examples

### Minimal Tool Approval

**RunFinished (interrupt):**
```json
{
  "type": "RUN_FINISHED",
  "threadId": "thread-1",
  "runId": "run-1",
  "outcome": {
    "type": "interrupt",
    "interrupts": [
      {
        "id": "int-abc123",
        "reason": "tool_call",
        "message": "Send email to a@b.com with subject 'Hi'?",
        "toolCallId": "tc-001",
        "responseSchema": {
          "type": "object",
          "properties": { "approved": { "type": "boolean" } },
          "required": ["approved"]
        }
      }
    ]
  }
}
```

**Resume (Run 2):**
```json
{
  "threadId": "thread-1",
  "runId": "run-2",
  "resume": [
    { "interruptId": "int-abc123", "status": "resolved", "payload": { "approved": true } }
  ]
}
```

### Non-Tool Input Request

```json
{
  "type": "RUN_FINISHED",
  "threadId": "thread-4",
  "runId": "run-30",
  "outcome": {
    "type": "interrupt",
    "interrupts": [
      {
        "id": "int-form",
        "reason": "input_required",
        "message": "Please provide the quarterly filing details.",
        "responseSchema": {
          "type": "object",
          "properties": {
            "quarter": { "type": "string", "enum": ["Q1", "Q2", "Q3", "Q4"] },
            "year": { "type": "integer", "minimum": 2000 },
            "revenue": { "type": "number" }
          },
          "required": ["quarter", "year", "revenue"]
        },
        "expiresAt": "2026-04-20T17:00:00Z"
      }
    ]
  }
}
```

### Parallel Interrupts

```json
{
  "outcome": {
    "type": "interrupt",
    "interrupts": [
      { "id": "i-1", "reason": "tool_call", "toolCallId": "tc-a", "message": "Approve sendEmail to x@y.com?" },
      { "id": "i-2", "reason": "tool_call", "toolCallId": "tc-b", "message": "Approve sendEmail to y@z.com?" },
      { "id": "i-3", "reason": "tool_call", "toolCallId": "tc-c", "message": "Approve sendEmail to z@w.com?" }
    ]
  }
}
```

**Resume (approve two, cancel one):**
```json
{
  "resume": [
    { "interruptId": "i-1", "status": "resolved", "payload": { "approved": true } },
    { "interruptId": "i-2", "status": "resolved", "payload": { "approved": true } },
    { "interruptId": "i-3", "status": "cancelled" }
  ]
}
```

---

## Framework Integrations

| Framework | Package | Interrupt Support |
|-----------|---------|-------------------|
| LangGraph | `@ag-ui/langgraph` / `ag-ui-langgraph` | Full. Opt-in via `emitInterruptOutcome` / `emit_interrupt_outcome` (default off for legacy compat). Legacy `CustomEvent(name="on_interrupt")` emitted by default. |
| AWS Strands | `@ag-ui/aws-strands` | Full. Forwards native Strands interrupts via `RunFinishedEvent.outcome`. |

---

## Capability Declaration

Agents declare interrupt support via `humanInTheLoop` capabilities:

```typescript
humanInTheLoop: {
  supported: true,
  approvals: true,
  interrupts: true,
  approveWithEdits: true,  // if editedArgs pattern is supported
}
```

See [10-capabilities.md](./10-capabilities.md) for full capability details.
