# AG-UI Protocol — Reasoning

Source: https://docs.ag-ui.com/concepts/reasoning

## Overview

AG-UI provides first-class support for LLM chain-of-thought reasoning,
addressing three key challenges:

1. **Reasoning visibility** — Surface reasoning signals (summaries) without
   exposing raw chain-of-thought
2. **State continuity** — Maintain reasoning context across turns using
   encrypted reasoning items, even under `store:false` or zero data retention
   (ZDR) policies
3. **Privacy compliance** — Support enterprise privacy requirements while
   preserving reasoning capabilities

---

## ReasoningMessage Type

```typescript
interface ReasoningMessage {
  id: string
  role: "reasoning"
  content: string           // Reasoning content visible to the client (may be summary)
  encryptedValue?: string   // Opaque encrypted chain-of-thought for state continuity
}
```

**Key properties:**
- Separate from assistant messages — avoids polluting conversation history
- Streamable via reasoning events
- Optional encryption for ZDR / `store:false` scenarios

---

## Reasoning Event Lifecycle

### Full Flow

```
REASONING_START           { messageId: "reasoning-001" }
  REASONING_MESSAGE_START { messageId: "msg-123", role: "reasoning" }
  REASONING_MESSAGE_CONTENT { messageId: "msg-123", delta: "Let me think..." }
  REASONING_MESSAGE_CONTENT { messageId: "msg-123", delta: " step by step..." }
  REASONING_MESSAGE_END   { messageId: "msg-123" }
  REASONING_ENCRYPTED_VALUE { subtype: "message", entityId: "msg-123", encryptedValue: "..." }  // optional
REASONING_END             { messageId: "reasoning-001" }
```

### Event Reference

| Event | Purpose |
|-------|---------|
| `REASONING_START` | Marks beginning of a reasoning phase |
| `REASONING_MESSAGE_START` | Begins a streaming visible reasoning message |
| `REASONING_MESSAGE_CONTENT` | Delivers reasoning content chunk |
| `REASONING_MESSAGE_END` | Completes a reasoning message |
| `REASONING_MESSAGE_CHUNK` | Convenience — auto-manages message lifecycle |
| `REASONING_END` | Marks completion of the reasoning phase |
| `REASONING_ENCRYPTED_VALUE` | Attaches encrypted chain-of-thought to a message or tool call |

---

## Visibility Control

Agents control what reasoning reaches the user:

| Strategy | Implementation |
|----------|---------------|
| **Full visibility** | Stream complete chain-of-thought via `REASONING_MESSAGE_CONTENT` |
| **Summary only** | Emit condensed summary; attach detailed reasoning as `REASONING_ENCRYPTED_VALUE` |
| **Hidden** | Use only `REASONING_ENCRYPTED_VALUE` — no visible streaming |

---

## Encrypted Reasoning

### Purpose

Encrypted values allow the agent to preserve reasoning state across conversation
turns without the client being able to read the content. The client stores and
forwards encrypted blobs opaquely — only the agent (or authorized backend) can
decrypt them.

### ReasoningEncryptedValue Event

```typescript
type ReasoningEncryptedValueEvent = BaseEvent & {
  type: EventType.REASONING_ENCRYPTED_VALUE
  subtype: "message" | "tool-call"
  entityId: string        // ID of the message or tool call
  encryptedValue: string  // Opaque encrypted blob
}
```

### Use Cases

- **Message reasoning** — Attach encrypted reasoning to an `AssistantMessage`
  or `ReasoningMessage` to preserve context for follow-up turns
- **Tool call reasoning** — Capture why the agent chose specific arguments or
  how it interpreted results

### Passing Encrypted Reasoning Back

On subsequent requests, include stored encrypted values in messages:

```typescript
messages: [
  ...previousMessages,
  {
    id: "reasoning-002",
    role: "reasoning",
    content: "Analyzing your request...",  // visible summary
    encryptedValue: storedEncryptedBlob,   // opaque to client
  },
  { id: "user-001", role: "user", content: "Follow up question..." },
]
```

---

## Privacy and Compliance

| Requirement | Solution |
|-------------|----------|
| GDPR right to erasure | Encrypted content discardable without losing reasoning capability |
| SOC 2 data handling | Reasoning content never stored in plaintext on client |
| HIPAA minimum necessary | Only summaries exposed; detailed reasoning stays encrypted |
| Audit logging | `REASONING_START` / `REASONING_END` provide audit trail without content exposure |

---

## Implementation Examples

### Basic Visible Reasoning

```python
yield { "type": "REASONING_START", "messageId": "reasoning-001" }
yield { "type": "REASONING_MESSAGE_START", "messageId": "msg-123", "role": "reasoning" }
yield { "type": "REASONING_MESSAGE_CONTENT", "messageId": "msg-123", "delta": "Let me think..." }
yield { "type": "REASONING_MESSAGE_END", "messageId": "msg-123" }
yield { "type": "REASONING_END", "messageId": "reasoning-001" }
```

### ZDR-Compliant (Encrypted Only)

```python
encrypted = await encrypt(detailed_chain_of_thought, secret_key)

yield { "type": "REASONING_START", "messageId": "reasoning-003" }
# Only emit a high-level summary
yield { "type": "REASONING_MESSAGE_CHUNK", "messageId": "summary-001", "delta": "Processing securely..." }
yield { "type": "REASONING_MESSAGE_CHUNK", "messageId": "summary-001", "delta": "" }  # closes message
# Attach encrypted full reasoning
yield {
  "type": "REASONING_ENCRYPTED_VALUE",
  "subtype": "message",
  "entityId": "summary-001",
  "encryptedValue": encrypted
}
yield { "type": "REASONING_END", "messageId": "reasoning-003" }
```

### Attaching Encrypted Reasoning to Tool Calls

```python
yield { "type": "TOOL_CALL_START",  "toolCallId": "tool-123", "toolCallName": "search_database" }
yield { "type": "TOOL_CALL_ARGS",   "toolCallId": "tool-123", "delta": '{"query": "user prefs"}' }
yield { "type": "TOOL_CALL_END",    "toolCallId": "tool-123" }

# Explain (encrypted) why this tool was chosen
yield {
  "type": "REASONING_ENCRYPTED_VALUE",
  "subtype": "tool-call",
  "entityId": "tool-123",
  "encryptedValue": "encrypted-reasoning..."
}
```

### Using the Chunk Convenience Event

```python
yield { "type": "REASONING_MESSAGE_CHUNK", "messageId": "msg-789", "delta": "Analyzing..." }
yield { "type": "REASONING_MESSAGE_CHUNK", "messageId": "msg-789", "delta": " Considering..." }
yield { "type": "REASONING_MESSAGE_CHUNK", "messageId": "msg-789", "delta": "" }  # closes automatically
```

---

## Client Handling

```typescript
function handleEvent(event: BaseEvent) {
  switch (event.type) {
    case EventType.REASONING_START:
      showThinkingIndicator()
      break

    case EventType.REASONING_MESSAGE_CONTENT:
      appendReasoningText(event.messageId, event.delta)
      break

    case EventType.REASONING_ENCRYPTED_VALUE:
      if (event.subtype === "message") {
        storeMessageEncryptedValue(event.entityId, event.encryptedValue)
      } else if (event.subtype === "tool-call") {
        storeToolCallEncryptedValue(event.entityId, event.encryptedValue)
      }
      break

    case EventType.REASONING_END:
      hideThinkingIndicator()
      break
  }
}
```

---

## Migration from Deprecated Thinking Events

| Deprecated | Replacement |
|------------|-------------|
| `THINKING_START` | `REASONING_START` |
| `THINKING_END` | `REASONING_END` |
| `THINKING_TEXT_MESSAGE_START` | `REASONING_MESSAGE_START` |
| `THINKING_TEXT_MESSAGE_CONTENT` | `REASONING_MESSAGE_CONTENT` |
| `THINKING_TEXT_MESSAGE_END` | `REASONING_MESSAGE_END` |

---

## Capability Declaration

```typescript
reasoning: {
  supported: true,
  streaming: true,    // reasoning streamed incrementally
  encrypted: false,   // set true for ZDR mode
}
```
