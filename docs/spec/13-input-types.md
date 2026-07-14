# AG-UI Protocol — Input Types (RunAgentInput)

Source: https://docs.ag-ui.com/sdk/js/core/types

## RunAgentInput

The primary input structure sent to an agent for each run. In the HTTP API,
this is the body of the `POST` request.

```typescript
type RunAgentInput = {
  threadId: string          // ID of the conversation thread
  runId: string             // ID of this run (unique per run)
  parentRunId?: string      // ID of the run that spawned this run (branching)
  state: any                // Current shared state
  messages: Message[]       // Full conversation history
  tools: Tool[]             // Client-provided tools for this run only
  context: Context[]        // Additional context snippets
  forwardedProps: any       // Arbitrary props forwarded to the agent
  resume?: ResumeItem[]     // Interrupt resume payloads (see interrupts spec)
}
```

| Field | Required | Description |
|-------|----------|-------------|
| `threadId` | ✅ | Conversation thread identifier; must be stable across runs |
| `runId` | ✅ | Unique ID for this run |
| `parentRunId` | ❌ | For branching/time travel; refers to a prior run in the same thread |
| `state` | ✅ | Current shared state object (can be `{}` if unused) |
| `messages` | ✅ | Full conversation history up to this point |
| `tools` | ✅ | Client-provided tool definitions (can be `[]`) |
| `context` | ✅ | Additional contextual information (can be `[]`) |
| `forwardedProps` | ✅ | Pass-through props (auth tokens, debug flags, etc.) |
| `resume` | ❌ | Non-empty when resuming after an interrupt |

---

## Context Type

Represents a piece of contextual information provided alongside messages:

```typescript
type Context = {
  description: string   // What this context represents
  value: string         // The actual context value
}
```

Example:
```typescript
context: [
  { description: "Current page URL", value: "https://app.example.com/dashboard" },
  { description: "User timezone",    value: "America/New_York" },
]
```

---

## Tool Type

```typescript
type Tool = {
  name: string         // Unique identifier
  description: string  // Human and LLM-readable purpose
  parameters: any      // JSON Schema defining accepted parameters
}
```

---

## Resume Item (for Interrupts)

```typescript
type ResumeItem = {
  interruptId: string                  // Matches Interrupt.id from RunFinished
  status: "resolved" | "cancelled"
  payload?: any                        // Response payload (validated against responseSchema)
}
```

See [07-interrupts.md](./07-interrupts.md) for full interrupt/resume protocol.

---

## Multimodal Input Content

User messages support multimodal content fragments:

```typescript
type InputContent =
  | TextInputContent
  | ImageInputContent
  | AudioInputContent
  | VideoInputContent
  | DocumentInputContent

// Source — two variants:
type InputContentDataSource = { type: "data"; value: string; mimeType: string }   // base64
type InputContentUrlSource  = { type: "url";  value: string; mimeType?: string }  // remote URL
type InputContentSource = InputContentDataSource | InputContentUrlSource

interface TextInputContent {
  type: "text"
  text: string
}

interface ImageInputContent {
  type: "image"
  source: InputContentSource
  metadata?: Record<string, unknown>
}

interface AudioInputContent {
  type: "audio"
  source: InputContentSource
  metadata?: Record<string, unknown>
}

interface VideoInputContent {
  type: "video"
  source: InputContentSource
  metadata?: Record<string, unknown>
}

interface DocumentInputContent {
  type: "document"
  source: InputContentSource
  metadata?: Record<string, unknown>
}
```

### UserMessage with Multimodal Content

```typescript
const userMessage: UserMessage = {
  id: "msg-001",
  role: "user",
  content: [
    { type: "text", text: "What's in this image?" },
    {
      type: "image",
      source: { type: "url", value: "https://example.com/photo.jpg" },
    },
  ],
}
```

---

## State Type

State is a flexible, agent-defined structure:

```typescript
type State = any   // Any JSON-serializable object
```

Common patterns:
```typescript
// Simple key-value
state: { language: "English", theme: "dark" }

// Rich nested state
state: {
  currentTask: "research",
  draft: { title: "", sections: [] },
  userPreferences: { verbosity: "concise" },
  proposal: null,
}
```
