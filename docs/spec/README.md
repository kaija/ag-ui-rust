# AG-UI Protocol Specification

Extracted from https://docs.ag-ui.com — July 2026.

This directory contains a comprehensive reference for the AG-UI (Agent–User
Interaction Protocol) specification, organized by topic. All content is
sourced from the official documentation and the TypeScript SDK type definitions.

---

## Files

| File | Topic | Description |
|------|-------|-------------|
| [00-overview.md](./00-overview.md) | Overview | What AG-UI is, why it exists, protocol landscape, supported integrations |
| [01-architecture.md](./01-architecture.md) | Core Architecture | Design principles, component diagram, protocol abstraction, HTTP client, event categories |
| [02-events.md](./02-events.md) | Events | Complete event type reference — all 27 event types with TypeScript definitions, field tables, and flow patterns |
| [03-agents.md](./03-agents.md) | Agents | AbstractAgent, HttpAgent, custom agents, configuration, running, capabilities |
| [04-messages.md](./04-messages.md) | Messages | All 7 message types (User, Assistant, System, Tool, Activity, Developer, Reasoning), multimodal content, tool calls, vendor neutrality |
| [05-middleware.md](./05-middleware.md) | Middleware | Function-based and class-based middleware, built-in filters, execution order, patterns |
| [06-state-management.md](./06-state-management.md) | State Management | Snapshot/delta pattern, JSON Patch (RFC 6902), RunAgentInput state field, best practices |
| [07-interrupts.md](./07-interrupts.md) | Interrupts | Interrupt-aware lifecycle, Interrupt type, reason taxonomy, resume protocol, contract rules, examples |
| [08-reasoning.md](./08-reasoning.md) | Reasoning | Chain-of-thought visibility, ReasoningMessage, encrypted values, ZDR compliance, event flow |
| [09-serialization.md](./09-serialization.md) | Serialization | Stream serialization, event compaction, branching/time travel, normalized input |
| [10-capabilities.md](./10-capabilities.md) | Capabilities | AgentCapabilities interface, all capability categories, implementing getCapabilities(), client usage patterns |
| [11-tools.md](./11-tools.md) | Tools | Tool structure, frontend-defined vs backend tools, tool call lifecycle, human-in-the-loop, examples |
| [12-generative-ui.md](./12-generative-ui.md) | Generative UI | Supported specs (A2UI, Open-JSON-UI, MCP-UI), delivery mechanisms, ActivityMessage, custom UI |
| [13-input-types.md](./13-input-types.md) | Input Types | RunAgentInput, Context, Tool, ResumeItem, multimodal InputContent types |

---

## Quick Reference

### Event Type Enum (all 27 values)

```
RUN_STARTED, RUN_FINISHED, RUN_ERROR, STEP_STARTED, STEP_FINISHED
TEXT_MESSAGE_START, TEXT_MESSAGE_CONTENT, TEXT_MESSAGE_END, TEXT_MESSAGE_CHUNK
TOOL_CALL_START, TOOL_CALL_ARGS, TOOL_CALL_END, TOOL_CALL_RESULT, TOOL_CALL_CHUNK
STATE_SNAPSHOT, STATE_DELTA, MESSAGES_SNAPSHOT
ACTIVITY_SNAPSHOT, ACTIVITY_DELTA
REASONING_START, REASONING_MESSAGE_START, REASONING_MESSAGE_CONTENT,
REASONING_MESSAGE_END, REASONING_MESSAGE_CHUNK, REASONING_END,
REASONING_ENCRYPTED_VALUE
RAW, CUSTOM
```

### Message Roles
`"developer"` | `"system"` | `"assistant"` | `"user"` | `"tool"` | `"activity"` | `"reasoning"`

### Core Protocol Contract
- Every run MUST begin with `RUN_STARTED` and end with `RUN_FINISHED` or `RUN_ERROR`
- `STATE_SNAPSHOT` must replace (not merge) client state entirely
- `STATE_DELTA` uses RFC 6902 JSON Patch; apply operations sequentially
- `MessagesSnapshot` replaces the full conversation history
- Client-provided tools go in `RunAgentInput.tools` only; backend tools stay server-side
- Interrupt resumes must address ALL open interrupts in one `resume` array
- `REASONING_ENCRYPTED_VALUE` blobs are opaque to the client; store and forward only

### Mandatory Event Sequence per Run
```
RUN_STARTED
  [STEP_STARTED ... STEP_FINISHED]*
  [TEXT_MESSAGE_START ... TEXT_MESSAGE_END]*
  [TOOL_CALL_START ... TOOL_CALL_END ... TOOL_CALL_RESULT]*
  [STATE_SNAPSHOT | STATE_DELTA]*
  [REASONING_START ... REASONING_END]*
RUN_FINISHED | RUN_ERROR
```
