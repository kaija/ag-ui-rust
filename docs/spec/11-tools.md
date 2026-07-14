# AG-UI Protocol — Tools

Source: https://docs.ag-ui.com/concepts/tools

## Overview

Tools are functions that agents can call to:

1. Request specific information
2. Perform actions in external systems
3. Ask for human input or confirmation
4. Access specialized capabilities

AG-UI distinguishes two categories:

| Category | Defined by | Passed via | Purpose |
|----------|------------|------------|---------|
| **Client-provided tools** | Frontend application | `RunAgentInput.tools` | UI actions, approvals, user-mediated workflows |
| **Backend-defined tools** | Agent/framework config | Agent internals | Server-side capabilities (search, code execution, etc.) |

> `RunAgentInput.tools` is **only** for client-provided tools. Backend tools
> should remain in the backend agent or framework configuration and may be
> advertised via agent capabilities.

---

## Tool Structure

```typescript
interface Tool {
  name: string          // Unique identifier (action-oriented, e.g. "confirmAction")
  description: string   // Thorough explanation of when and how to use the tool
  parameters: {
    type: "object"
    properties: {
      [key: string]: JsonSchemaProperty
    }
    required?: string[]
  }
}
```

The `parameters` field uses [JSON Schema](https://json-schema.org/) to define
the accepted arguments. Both the agent (to generate valid calls) and the
frontend (to validate and parse arguments) use this schema.

---

## Frontend-Defined Tools

Tools are defined in the frontend and passed to the agent at runtime:

```typescript
const userConfirmationTool: Tool = {
  name: "confirmAction",
  description: "Ask the user to confirm a specific action before proceeding",
  parameters: {
    type: "object",
    properties: {
      action: {
        type: "string",
        description: "The action that needs user confirmation",
      },
      importance: {
        type: "string",
        enum: ["low", "medium", "high", "critical"],
        description: "The importance level of the action",
      },
      details: {
        type: "string",
        description: "Additional details about the action",
      },
    },
    required: ["action"],
  },
}

agent.runAgent({ tools: [userConfirmationTool] })
```

**Advantages:**
- Frontend controls what capabilities are available to the agent
- Tools can be added/removed based on user permissions, context, or app state
- Sensitive operations are controlled by the application, not the agent
- Clear separation of concerns (agent reasons; frontend executes)

---

## Tool Call Lifecycle

```
TOOL_CALL_START { toolCallId, toolCallName, parentMessageId? }
TOOL_CALL_ARGS  { toolCallId, delta }    ← one or more JSON fragments
TOOL_CALL_ARGS  { toolCallId, delta }
...
TOOL_CALL_END   { toolCallId }
                                         ← frontend executes tool
TOOL_CALL_RESULT { messageId, toolCallId, content, role?: "tool" }
                                         ← result becomes part of history
```

### Streaming Arguments

```typescript
// Three TOOL_CALL_ARGS events building a JSON object
{ toolCallId: "tool-123", delta: '{"act' }
{ toolCallId: "tool-123", delta: 'ion":"Depl' }
{ toolCallId: "tool-123", delta: 'oy the application to production"}' }
// Concatenated: { "action": "Deploy the application to production" }
```

### Tool Result Message

```typescript
{
  id: "result-789",
  role: "tool",
  content: "true",          // result as string
  toolCallId: "tool-123"    // references original tool call
}
```

---

## Human-in-the-Loop Pattern

The tool system naturally implements human-in-the-loop workflows:

```
1. Agent calls confirmAction tool with decision details
2. Frontend renders confirmation dialog to user
3. User approves or rejects
4. Frontend sends user's decision back as ToolMessage
5. Agent continues with awareness of user's choice
```

Use cases:
- **Approval workflows** — AI suggests; human approves
- **Data verification** — humans verify/correct AI-generated data
- **Collaborative decisions** — AI + human jointly solve problems
- **Supervised learning** — human feedback improves AI decisions

---

## Tool Examples

### User Confirmation

```typescript
{
  name: "confirmAction",
  description: "Ask the user to confirm an action",
  parameters: {
    type: "object",
    properties: {
      action:     { type: "string", description: "The action to confirm" },
      importance: { type: "string", enum: ["low", "medium", "high", "critical"] },
    },
    required: ["action"],
  },
}
```

### Data Retrieval

```typescript
{
  name: "fetchUserData",
  description: "Retrieve data about a specific user",
  parameters: {
    type: "object",
    properties: {
      userId: { type: "string", description: "ID of the user" },
      fields: { type: "array", items: { type: "string" }, description: "Fields to retrieve" },
    },
    required: ["userId"],
  },
}
```

### UI Navigation

```typescript
{
  name: "navigateTo",
  description: "Navigate to a different page or view",
  parameters: {
    type: "object",
    properties: {
      destination: { type: "string", description: "Destination page or view" },
      params:      { type: "object", description: "Optional navigation parameters" },
    },
    required: ["destination"],
  },
}
```

### Content Generation

```typescript
{
  name: "generateImage",
  description: "Generate an image based on a description",
  parameters: {
    type: "object",
    properties: {
      prompt:     { type: "string", description: "Description of the image" },
      style:      { type: "string", description: "Visual style" },
      dimensions: {
        type: "object",
        properties: { width: { type: "number" }, height: { type: "number" } },
      },
    },
    required: ["prompt"],
  },
}
```

---

## ToolCallChunk Convenience Event

When emitting individual start/end events is cumbersome, use `TOOL_CALL_CHUNK`.
It expands automatically to `Start → Args → End`:

```typescript
// First chunk — must include toolCallId and toolCallName
{ type: "TOOL_CALL_CHUNK", toolCallId: "tc-1", toolCallName: "search", delta: '{"q":' }
// Subsequent chunks
{ type: "TOOL_CALL_CHUNK", toolCallId: "tc-1", delta: '"rust"}' }
// ToolCallEnd emitted automatically when stream switches IDs or completes
```

---

## Best Practices

| Practice | Reason |
|----------|--------|
| Use descriptive, action-oriented names | Helps the agent understand when to use the tool |
| Write thorough descriptions | LLMs rely on descriptions to select the right tool |
| Use precise JSON Schema | Constrains the agent to valid arguments |
| Only mark truly required fields | Avoids unnecessary friction |
| Implement robust error handling | Tool failures must be communicated via `ToolMessage.error` |
| Design confirmation UIs with context | Users need enough information to make informed decisions |
