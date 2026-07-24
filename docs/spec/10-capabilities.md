# AG-UI Protocol — Capabilities

Source: https://docs.ag-ui.com/concepts/capabilities

## Overview

Agents declare what they support at runtime through **capability discovery**.
Clients query an agent and adapt their behavior based on available features —
without guessing or hardcoding assumptions.

## How It Works

`AbstractAgent` exposes an optional `getCapabilities()` method:

```typescript
const capabilities = await agent.getCapabilities?.()

if (capabilities?.tools?.supported) {
  console.log(`Agent provides ${capabilities.tools.items?.length} tools`)
}
```

### Key Principles

| Principle | Description |
|-----------|-------------|
| **Discovery only** | Agent declares what it can do; no negotiation |
| **Dynamic** | Returns current state at time of call |
| **Optional** | Agents that don't implement it return `undefined` |
| **Absent = unknown** | Only declare what you support; omitted fields mean not declared |

---

## AgentCapabilities Interface

```typescript
interface AgentCapabilities {
  identity?:       IdentityCapabilities
  transport?:      TransportCapabilities
  tools?:          ToolsCapabilities
  output?:         OutputCapabilities
  state?:          StateCapabilities
  multiAgent?:     MultiAgentCapabilities
  reasoning?:      ReasoningCapabilities
  multimodal?:     MultimodalCapabilities
  execution?:      ExecutionCapabilities
  humanInTheLoop?: HumanInTheLoopCapabilities
  custom?:         Record<string, unknown>   // escape hatch for non-standard caps
}
```

---

## Capability Categories

### Identity

Metadata about the agent. Useful for discovery UIs, agent marketplaces,
debugging, and routing.

```typescript
interface IdentityCapabilities {
  name?:             string   // Human-readable name for UIs
  type?:             string   // Framework powering this agent (e.g. "langgraph", "mastra")
  description?:      string   // What the agent does
  version?:          string   // Semantic version (e.g. "1.2.0")
  provider?:         string   // Org/team maintaining this agent
  documentationUrl?: string   // URL to docs or homepage
  metadata?:         Record<string, unknown>
}
```

### Transport

Declares supported transport mechanisms. Only set `true` for transports the
agent actually handles.

```typescript
interface TransportCapabilities {
  streaming?:          boolean  // SSE streaming (most agents enable this)
  websocket?:          boolean  // Persistent WebSocket connections
  httpBinary?:         boolean  // AG-UI binary protocol (protobuf over HTTP)
  pushNotifications?:  boolean  // Async updates via webhooks post-run
  resumable?:          boolean  // Resume interrupted streams via sequence numbers
}
```

### Tools

Tool calling capabilities. Distinguishes between agent-provided tools (in
`items`) and client-provided tools passed at runtime via `RunAgentInput.tools`.

```typescript
interface ToolsCapabilities {
  supported?:      boolean  // Can the agent make tool calls at all?
  items?:          Tool[]   // Tools this agent provides (not client-provided tools)
  parallelCalls?:  boolean  // Can the agent invoke multiple tools concurrently?
  clientProvided?: boolean  // Does the agent accept and use client-provided tools?
}
```

### Output

Output format support.

```typescript
interface OutputCapabilities {
  structuredOutput?:    boolean   // Can produce JSON output matching a provided schema
  supportedMimeTypes?:  string[]  // MIME types produced (e.g. ["text/plain", "application/json"])
}
```

### State

State and memory management capabilities.

```typescript
interface StateCapabilities {
  snapshots?:       boolean  // Emits STATE_SNAPSHOT events
  deltas?:          boolean  // Emits STATE_DELTA events (JSON Patch)
  memory?:          boolean  // Has long-term memory beyond current thread
  persistentState?: boolean  // State preserved across multiple runs in the same thread
}
```

### Multi-Agent

Multi-agent coordination capabilities.

```typescript
interface MultiAgentCapabilities {
  supported?:   boolean                              // Any multi-agent coordination
  delegation?:  boolean                             // Can delegate subtasks while retaining control
  handoffs?:    boolean                             // Can transfer conversation to another agent
  subAgents?:   Array<{ name: string; description?: string }>
}
```

### Reasoning

Chain-of-thought reasoning capabilities.

```typescript
interface ReasoningCapabilities {
  supported?:  boolean  // Produces reasoning/thinking tokens
  streaming?:  boolean  // Reasoning streamed incrementally
  encrypted?:  boolean  // Reasoning encrypted (ZDR mode — expect encryptedValue fields)
}
```

### Multimodal

Input and output modality support. Clients use this to show/hide upload
buttons, audio recorders, image pickers, etc.

```typescript
interface MultimodalInputCapabilities {
  image?:  boolean  // Processes image inputs
  audio?:  boolean  // Processes audio inputs
  video?:  boolean  // Processes video inputs
  pdf?:    boolean  // Processes PDF documents
  file?:   boolean  // Processes arbitrary file uploads
}

interface MultimodalOutputCapabilities {
  image?:  boolean  // Generates images
  audio?:  boolean  // Produces audio output (TTS, audio files)
}

interface MultimodalCapabilities {
  input?:   MultimodalInputCapabilities
  output?:  MultimodalOutputCapabilities
}
```

### Execution

Execution control and limits. Lets clients set timeout and iteration
expectations.

```typescript
interface ExecutionCapabilities {
  codeExecution?:     boolean  // Can execute code (Python, JS, etc.)
  sandboxed?:         boolean  // Code runs in isolated sandbox (only if codeExecution)
  maxIterations?:     number   // Max tool-call/reasoning iterations per run
  maxExecutionTime?:  number   // Max wall-clock time in milliseconds per run
}
```

### Human-in-the-Loop

HITL interaction support. Enable when the agent can pause for human input,
approval, or feedback.

```typescript
interface HumanInTheLoopCapabilities {
  supported?:       boolean  // Any HITL interaction
  approvals?:       boolean  // Can pause for approval before sensitive actions
  interventions?:   boolean  // Allows humans to modify plan mid-execution
  feedback?:        boolean  // Incorporates user feedback within current session
  interrupts?:      boolean  // Participates in AG-UI interrupt protocol
  approveWithEdits?: boolean // Tool-call interrupts accept editedArgs in resume payload
}
```

---

## Implementing getCapabilities()

### Custom Agent

```typescript
import { AbstractAgent, AgentCapabilities } from "@ag-ui/client"

class MyAgent extends AbstractAgent {
  async getCapabilities(): Promise<AgentCapabilities> {
    return {
      identity: {
        name: "my-agent",
        description: "A custom agent with tool support",
        version: "1.0.0",
      },
      transport: { streaming: true },
      tools: {
        supported: true,
        items: this.getRegisteredTools(),
        clientProvided: true,
      },
      state: { snapshots: true, deltas: true },
      humanInTheLoop: {
        supported: true,
        interrupts: true,
        approveWithEdits: true,
      },
    }
  }
}
```

### Dynamic Capabilities

`getCapabilities()` returns a live snapshot — it reflects the agent's current
state at the time of the call:

```typescript
let caps = await agent.getCapabilities()
console.log(caps.tools?.items?.length) // 5

agent.registerTool(newTool)

caps = await agent.getCapabilities()
console.log(caps.tools?.items?.length) // 6
```

---

## Client Usage Patterns

### Adaptive UI

```typescript
const capabilities = await agent.getCapabilities?.()

if (capabilities?.reasoning?.supported)        showReasoningPanel()
if (capabilities?.multiAgent?.subAgents?.length) showSubAgentSelector(capabilities.multiAgent.subAgents)
if (capabilities?.humanInTheLoop?.approvals)   enableApprovalWorkflow()
if (capabilities?.multimodal?.input?.image)    showImageUpload()
```

### Feature Gating

```typescript
const canStream        = capabilities?.transport?.streaming     ?? false
const canStructuredOut = capabilities?.output?.structuredOutput ?? false
const hasMemory        = capabilities?.state?.memory            ?? false
```

### Custom Capabilities

```typescript
const rateLimit = capabilities?.custom?.rateLimit as { maxRequestsPerMinute: number } | undefined
if (rateLimit) configureThrottling(rateLimit.maxRequestsPerMinute)
```
