# AG-UI Protocol — Core Architecture

Source: https://docs.ag-ui.com/concepts/architecture

## Design Principles

AG-UI is lightweight and minimally opinionated:

1. **Event-Driven Communication** — Agents emit any of the 16+ standardized
   event types during execution, creating a stream of updates clients process.
2. **Bidirectional Interaction** — Agents accept input from users, enabling
   collaborative human-AI workflows.
3. **Flexible Event Structure** — Events don't need to match AG-UI's format
   exactly; they just need to be AG-UI-compatible. Existing agent frameworks can
   adapt their native event formats with minimal effort.
4. **Transport Agnostic** — AG-UI doesn't mandate how events are delivered.

## Architectural Components

```
┌─────────────────────────────────────────────────────────┐
│                     Application                          │
│            (chat UI or any AI-enabled app)               │
└──────────────────────┬──────────────────────────────────┘
                       │
┌──────────────────────▼──────────────────────────────────┐
│                   AG-UI Client                           │
│         (HttpAgent or protocol-specific client)          │
└──────────────────────┬──────────────────────────────────┘
                       │  RunAgentInput (POST body)
                       │  ◄── Observable<BaseEvent> stream
┌──────────────────────▼──────────────────────────────────┐
│               Secure Proxy (optional)                    │
│    (backend service, auth layer, additional capabilities)│
└──────────────────────┬──────────────────────────────────┘
                       │
┌──────────────────────▼──────────────────────────────────┐
│                    Agent Backend                         │
│        (LLM, RAG, multi-agent, custom AI system)         │
└─────────────────────────────────────────────────────────┘
```

- **Application** — User-facing apps (chat, any AI-enabled application)
- **AG-UI Client** — Generic communication client (`HttpAgent`) or specialized
  client for connecting to existing protocols
- **Agents** — Backend AI agents that process requests and generate streaming
  responses
- **Secure Proxy** — Optional backend service providing additional capabilities
  (auth, rate-limiting, routing)

## Core Protocol Abstraction

The protocol's primary abstraction enables applications to run agents and
receive a stream of events:

```typescript
// Core agent execution interface
type RunAgent = () => Observable<BaseEvent>

class MyAgent extends AbstractAgent {
  run(input: RunAgentInput): RunAgent {
    const { threadId, runId } = input
    return () =>
      from([
        { type: EventType.RUN_STARTED, threadId, runId },
        {
          type: EventType.MESSAGES_SNAPSHOT,
          messages: [
            { id: "msg_1", role: "assistant", content: "Hello, world!" }
          ],
        },
        { type: EventType.RUN_FINISHED, threadId, runId },
      ])
  }
}
```

**Universal compatibility**: Connect to any protocol by implementing:
```
run(input: RunAgentInput) -> Observable<BaseEvent>
```

## HTTP Client (`HttpAgent`)

The standard HTTP client accepts POST requests with a body of type
`RunAgentInput` and receives a stream of `BaseEvent` objects.

Supported transports:
- **HTTP SSE** — text-based streaming, wide compatibility, easy to debug
- **HTTP binary protocol** — highly performant, space-efficient, for production

## Event Categories

| Category | Events |
|----------|--------|
| Lifecycle | `RUN_STARTED`, `RUN_FINISHED`, `RUN_ERROR`, `STEP_STARTED`, `STEP_FINISHED` |
| Text Messages | `TEXT_MESSAGE_START`, `TEXT_MESSAGE_CONTENT`, `TEXT_MESSAGE_END` |
| Tool Calls | `TOOL_CALL_START`, `TOOL_CALL_ARGS`, `TOOL_CALL_END`, `TOOL_CALL_RESULT` |
| State Management | `STATE_SNAPSHOT`, `STATE_DELTA`, `MESSAGES_SNAPSHOT` |
| Activity | `ACTIVITY_SNAPSHOT`, `ACTIVITY_DELTA` |
| Reasoning | `REASONING_START`, `REASONING_MESSAGE_START`, `REASONING_MESSAGE_CONTENT`, `REASONING_MESSAGE_END`, `REASONING_MESSAGE_CHUNK`, `REASONING_END`, `REASONING_ENCRYPTED_VALUE` |
| Special | `RAW`, `CUSTOM` |

## Running an Agent

```typescript
const agent = new HttpAgent({
  url: "https://your-agent-endpoint.com/agent",
  agentId: "unique-agent-id",
  threadId: "conversation-thread"
});

agent.runAgent({
  tools: [...],
  context: [...]
}).subscribe({
  next: (event) => {
    switch(event.type) {
      case EventType.TEXT_MESSAGE_CONTENT:
        // Update UI with new content
        break;
    }
  },
  error: (error) => console.error("Agent error:", error),
  complete: () => console.log("Agent run complete")
});
```

## State Management Summary

AG-UI provides two efficient state sync mechanisms:

- **`STATE_SNAPSHOT`** — Complete state representation at a point in time.
  Replace existing client state entirely.
- **`STATE_DELTA`** — Incremental state changes using JSON Patch (RFC 6902).
  Apply operations sequentially.
- **`MESSAGES_SNAPSHOT`** — Complete conversation history.

## Middleware Layer

AG-UI includes a built-in middleware layer that sits between agent execution and
event consumer, enabling:
- Event transformation and filtering
- Logging, metrics, authentication
- Rate limiting, error recovery

See [05-middleware.md](./05-middleware.md) for full details.
