# AG-UI Protocol — Agents

Source: https://docs.ag-ui.com/concepts/agents

## What Is an Agent?

In AG-UI, an agent is a class that:

1. Manages conversation state and message history
2. Processes incoming messages and context
3. Generates responses through an event-driven streaming interface
4. Follows a standardized protocol for communication

Agents can connect to any AI service: LLMs (GPT-4, Claude), custom AI systems,
RAG systems, or multi-agent systems.

## Agent Architecture

All agents extend `AbstractAgent`:

```typescript
import { AbstractAgent } from "@ag-ui/client"

class MyAgent extends AbstractAgent {
  run(input: RunAgentInput): RunAgent {
    // Must return a factory: () => Observable<BaseEvent>
  }
}
```

### Core Components

| Component | Description |
|-----------|-------------|
| **Configuration** | Agent ID, thread ID, initial state |
| **Messages** | Conversation history (user and assistant messages) |
| **State** | Structured data persisting across interactions |
| **Events** | Standardized messages for communication with clients |
| **Tools** | Functions agents can use to interact with external systems |

## Agent Types

### AbstractAgent

Base class for all agents. Handles core event processing, state management, and
message history.

### HttpAgent

Connects to remote AI services via HTTP POST. Accepts `RunAgentInput` as body
and streams `BaseEvent` objects.

```typescript
import { HttpAgent } from "@ag-ui/client"

const agent = new HttpAgent({
  url: "https://your-agent-endpoint.com/agent",
  headers: {
    Authorization: "Bearer your-api-key",
  },
})
```

### Custom Agents

Extend `AbstractAgent` and implement `run()` to integrate any AI service.

## Agent Configuration

```typescript
interface AgentConfig {
  agentId?: string          // Unique identifier for the agent
  description?: string      // Human-readable description
  threadId?: string         // Conversation thread identifier
  initialMessages?: Message[]
  initialState?: State
}

const agent = new HttpAgent({
  agentId: "my-agent-123",
  description: "A helpful assistant",
  threadId: "thread-456",
  initialMessages: [
    { id: "1", role: "system", content: "You are a helpful assistant." },
  ],
  initialState: { preferredLanguage: "English" },
})
```

## Implementing a Custom Agent

```typescript
import {
  AbstractAgent, RunAgent, RunAgentInput, EventType, BaseEvent,
} from "@ag-ui/client"
import { Observable } from "rxjs"

class SimpleAgent extends AbstractAgent {
  run(input: RunAgentInput): RunAgent {
    const { threadId, runId } = input

    return () =>
      new Observable<BaseEvent>((observer) => {
        observer.next({ type: EventType.RUN_STARTED, threadId, runId })

        const messageId = Date.now().toString()

        observer.next({ type: EventType.TEXT_MESSAGE_START, messageId, role: "assistant" })
        observer.next({ type: EventType.TEXT_MESSAGE_CONTENT, messageId, delta: "Hello, world!" })
        observer.next({ type: EventType.TEXT_MESSAGE_END, messageId })

        observer.next({ type: EventType.RUN_FINISHED, threadId, runId })
        observer.complete()
      })
  }
}
```

## Running an Agent

```typescript
const agent = new HttpAgent({ url: "https://your-agent-endpoint.com/agent" })

agent.messages = [
  { id: "1", role: "user", content: "Hello, how can you help me today?" },
]

agent.runAgent({
  runId: "run_123",
  tools: [],
  context: [],
}).subscribe({
  next: (event) => {
    switch (event.type) {
      case EventType.TEXT_MESSAGE_CONTENT:
        console.log("Content:", event.delta)
        break
    }
  },
  error: (error) => console.error("Error:", error),
  complete: () => console.log("Run complete"),
})
```

## Agent State Management

```typescript
// Access current state
console.log(agent.state)

// Access messages
console.log(agent.messages)

// Clone an agent with its state
const clonedAgent = agent.clone()

// Observe state changes during a run
agent.runAgent().subscribe((event) => {
  if (event.type === EventType.STATE_DELTA) {
    console.log("New state:", agent.state)
  }
})
```

## Agent Capabilities

### Interactive Communication (Bidirectional)

- Real-time streaming responses character-by-character
- Immediate feedback loops
- Progress indicators for long-running operations
- Structured data exchange in both directions

### Tool Usage

Tools are **defined in the frontend and passed to the agent** at runtime via
`RunAgentInput.tools`. Agents cannot call tools not provided by the client.

```typescript
const confirmAction = {
  name: "confirmAction",
  description: "Ask the user to confirm a specific action",
  parameters: {
    type: "object",
    properties: {
      action: { type: "string" },
      importance: { type: "string", enum: ["low", "medium", "high", "critical"] },
    },
    required: ["action"],
  },
}

agent.runAgent({ tools: [confirmAction] })
```

Tool invocation sequence: `TOOL_CALL_START` → `TOOL_CALL_ARGS` → `TOOL_CALL_END`

### State Management

- `STATE_DELTA` — incremental state updates
- `STATE_SNAPSHOT` — complete state replacement
- Shared between agent and frontend

### Multi-Agent Collaboration

- Agents can delegate tasks to other specialized agents
- State and context can be transferred between agents
- Frontend maintains a consistent experience across agent transitions

### Human-in-the-Loop Workflows

- Agents can request human input on specific decisions
- Frontends can pause agent execution and resume after human feedback
- Human experts can review and modify agent outputs

### Conversational Memory

- Complete message history persists across interactions
- Messages synchronized between client and server
- Messages can include rich content (text, structured data, media)

```typescript
agent.messages.push({
  id: "msg_123",
  role: "user",
  content: "Can you explain that in more detail?",
})
```

### Metadata and Instrumentation

Agents can emit metadata about internal processes:
- Reasoning steps via custom events
- Performance metrics
- Source citations
- Confidence scores

## Capability Discovery

Agents can optionally declare their capabilities via `getCapabilities()`. See
[10-capabilities.md](./10-capabilities.md) for full details.

```typescript
const capabilities = await agent.getCapabilities?.()
```
