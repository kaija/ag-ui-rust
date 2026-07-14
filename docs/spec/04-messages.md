# AG-UI Protocol — Messages

Source: https://docs.ag-ui.com/concepts/messages  
Source: https://docs.ag-ui.com/sdk/js/core/types

## Overview

Messages form the backbone of communication in AG-UI. They represent the
conversation history between users and AI agents in a vendor-neutral format
compatible with any AI provider (OpenAI, Anthropic, custom models).

## Role Discriminator

```typescript
type Role =
  | "developer"
  | "system"
  | "assistant"
  | "user"
  | "tool"
  | "activity"
  | "reasoning"
```

## Base Message Structure

```typescript
interface BaseMessage {
  id: string                // Unique identifier for the message
  role: string              // Discriminator (see Role above)
  content?: string          // Optional text content
  name?: string             // Optional sender name
  encryptedContent?: string // Encrypted content for privacy-preserving state continuity
}
```

The `encryptedContent` field enables privacy-preserving workflows (ZDR
compliance, `store:false` scenarios) where sensitive content can be passed
across turns without exposing raw content.

---

## Message Types

### UserMessage

Messages from the end user. Supports both plain text and multimodal content.

```typescript
interface UserMessage {
  id: string
  role: "user"
  content: string | InputContent[]
  name?: string
}
```

#### Multimodal Content Types

```typescript
type InputContent =
  | TextInputContent
  | ImageInputContent
  | AudioInputContent
  | VideoInputContent
  | DocumentInputContent

type InputContentSource =
  | { type: "data"; value: string; mimeType: string }      // base64 data
  | { type: "url";  value: string; mimeType?: string }     // remote URL

interface TextInputContent     { type: "text";     text: string }
interface ImageInputContent    { type: "image";    source: InputContentSource; metadata?: Record<string, unknown> }
interface AudioInputContent    { type: "audio";    source: InputContentSource; metadata?: Record<string, unknown> }
interface VideoInputContent    { type: "video";    source: InputContentSource; metadata?: Record<string, unknown> }
interface DocumentInputContent { type: "document"; source: InputContentSource; metadata?: Record<string, unknown> }
```

### AssistantMessage

Messages from the AI assistant. May include tool calls instead of or in
addition to text content.

```typescript
interface AssistantMessage {
  id: string
  role: "assistant"
  content?: string           // Optional — may be absent if response is only tool calls
  name?: string
  toolCalls?: ToolCall[]
  encryptedContent?: string  // Encrypted content for state continuity
}
```

### SystemMessage

Instructions or context provided to the agent before the conversation.

```typescript
interface SystemMessage {
  id: string
  role: "system"
  content: string
  name?: string
}
```

### ToolMessage

Result from a tool execution. Links back to the original tool call via
`toolCallId`.

```typescript
interface ToolMessage {
  id: string
  role: "tool"
  content: string        // Result from the tool execution
  toolCallId: string     // ID of the tool call this responds to
  error?: string         // Set if the tool execution failed
  encryptedValue?: string // Encrypted chain-of-thought related to tool result interpretation
}
```

### ActivityMessage

Structured UI messages that exist only on the frontend. Used for progress
indicators, status updates, checklists, or any custom visual element.

```typescript
interface ActivityMessage {
  id: string
  role: "activity"
  activityType: string           // e.g. "PLAN", "SEARCH", "SCRAPE"
  content: Record<string, any>   // Structured payload rendered by the frontend
}
```

**Key properties:**
- **Frontend-only**: never forwarded to the agent/LLM
- **Customizable**: define your own `activityType` and `content`
- **Streamable**: can be updated over time via `ACTIVITY_SNAPSHOT` / `ACTIVITY_DELTA`
- Emitted via `ACTIVITY_SNAPSHOT` and `ACTIVITY_DELTA` events

### DeveloperMessage

Internal messages for development or debugging purposes.

```typescript
interface DeveloperMessage {
  id: string
  role: "developer"
  content: string
  name?: string
}
```

### ReasoningMessage

Agent's internal reasoning or chain-of-thought. Separate from assistant
messages to avoid polluting conversation history.

```typescript
interface ReasoningMessage {
  id: string
  role: "reasoning"
  content: string           // Visible reasoning content (may be a summary)
  encryptedValue?: string   // Encrypted full chain-of-thought for state continuity
}
```

**Key properties:**
- Emitted via `REASONING_MESSAGE_START/CONTENT/END` events
- Content may be a summary (full detail encrypted) or the full chain-of-thought
- Supports ZDR and `store:false` policies

### Message Union

```typescript
type Message =
  | DeveloperMessage
  | SystemMessage
  | AssistantMessage
  | UserMessage
  | ToolMessage
  | ActivityMessage
  | ReasoningMessage
```

---

## Tool Call Structure

Tool calls are embedded within `AssistantMessage.toolCalls`:

```typescript
interface ToolCall {
  id: string              // Unique ID for this tool call
  type: "function"        // Always "function"
  function: FunctionCall
  encryptedValue?: string // Encrypted reasoning about why this tool was called
}

interface FunctionCall {
  name: string            // Name of the function
  arguments: string       // JSON-encoded arguments string
}
```

**Example assistant message with tool calls:**
```json
{
  "id": "msg_123",
  "role": "assistant",
  "content": "I'll help you with that calculation.",
  "toolCalls": [
    {
      "id": "call_456",
      "type": "function",
      "function": {
        "name": "calculate",
        "arguments": "{\"expression\": \"24 * 7\"}"
      }
    }
  ]
}
```

**Corresponding tool result:**
```json
{
  "id": "result_789",
  "role": "tool",
  "content": "168",
  "toolCallId": "call_456"
}
```

---

## Message Synchronization

### Complete Snapshot

`MESSAGES_SNAPSHOT` delivers the complete conversation history. Used when:
- Initializing a conversation
- After connection interruptions
- When major state changes occur

```typescript
interface MessagesSnapshotEvent {
  type: EventType.MESSAGES_SNAPSHOT
  messages: Message[]
}
```

### Streaming New Messages

New messages are streamed incrementally:

```
TEXT_MESSAGE_START  { messageId, role }
TEXT_MESSAGE_CONTENT { messageId, delta }   ← one or more
...
TEXT_MESSAGE_END   { messageId }
```

---

## Vendor Neutrality

AG-UI messages map to any provider format. Example — converting to OpenAI:

```typescript
const openaiMessages = agUiMessages
  .filter(msg => ["user", "system", "assistant"].includes(msg.role))
  .map(msg => ({
    role: msg.role as "user" | "system" | "assistant",
    content: msg.content || "",
    ...(msg.role === "assistant" && msg.toolCalls
      ? {
          tool_calls: msg.toolCalls.map(tc => ({
            id: tc.id,
            type: tc.type,
            function: { name: tc.function.name, arguments: tc.function.arguments },
          })),
        }
      : {}),
  }))
```

---

## Streaming Tool Calls in Messages

Tool calls stream similarly to text messages:

```
TOOL_CALL_START  { toolCallId, toolCallName, parentMessageId? }
TOOL_CALL_ARGS   { toolCallId, delta }   ← JSON fragments
...
TOOL_CALL_END    { toolCallId }
```

The frontend accumulates `delta` chunks to reconstruct the complete JSON
arguments, then executes the tool and returns results as a `ToolMessage`.
