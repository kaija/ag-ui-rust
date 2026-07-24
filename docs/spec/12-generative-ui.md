# AG-UI Protocol — Generative UI

Source: https://docs.ag-ui.com/concepts/generative-ui-specs  
Source: https://docs.ag-ui.com/agentic-protocols

## Overview

AG-UI is **not** a generative UI specification — it is a **User Interaction
protocol** providing the bi-directional runtime connection between agents and
applications. However, AG-UI natively supports all major generative UI specs
and allows developers to define their own custom generative UI standards on top
of it.

---

## Generative UI Specifications

| Specification | Origin | Description |
|---------------|--------|-------------|
| **A2UI** | Google | Declarative, LLM-friendly Generative UI spec. JSONL-based and streaming, designed for platform-agnostic rendering. |
| **Open-JSON-UI** | OpenAI | Open standardization of OpenAI's internal declarative Generative UI schema. |
| **MCP-UI** | Microsoft + Shopify | Fully open, iframe-based Generative UI standard extending MCP for user-facing experiences. |

---

## How AG-UI Supports Generative UI

AG-UI agents can deliver UI components to frontends using several mechanisms:

### 1. Custom Events

The `CUSTOM` event is the primary vehicle for delivering generative UI payloads:

```typescript
{
  type: EventType.CUSTOM,
  name: "generative-ui",
  value: {
    spec: "open-json-ui",        // which spec the payload follows
    component: "DataTable",
    props: { columns: [...], rows: [...] }
  }
}
```

### 2. State Events

Structured UI state can be delivered via `STATE_SNAPSHOT` and `STATE_DELTA`,
and the frontend renders components based on state shape:

```typescript
// STATE_SNAPSHOT
{
  type: EventType.STATE_SNAPSHOT,
  snapshot: {
    ui: {
      type: "chart",
      data: { labels: [...], values: [...] }
    }
  }
}
```

### 3. Activity Events

For in-progress UI (checklists, search steps, plan visualization):

```typescript
// ACTIVITY_SNAPSHOT
{
  type: EventType.ACTIVITY_SNAPSHOT,
  messageId: "activity-001",
  activityType: "PLAN",
  content: {
    steps: [
      { id: 1, label: "Research topic",      status: "completed" },
      { id: 2, label: "Draft outline",       status: "in_progress" },
      { id: 3, label: "Write introduction",  status: "pending" },
    ]
  }
}

// ACTIVITY_DELTA — update a step status
{
  type: EventType.ACTIVITY_DELTA,
  messageId: "activity-001",
  activityType: "PLAN",
  patch: [
    { "op": "replace", "path": "/steps/1/status", "value": "completed" },
    { "op": "replace", "path": "/steps/2/status", "value": "in_progress" }
  ]
}
```

### 4. Tool-Based Generative UI

Agents invoke frontend-defined tools whose handlers render UI components:

```typescript
// Tool definition in frontend
const renderChartTool: Tool = {
  name: "renderChart",
  description: "Render a chart visualization",
  parameters: {
    type: "object",
    properties: {
      chartType: { type: "string", enum: ["bar", "line", "pie"] },
      data: {
        type: "object",
        properties: {
          labels: { type: "array", items: { type: "string" } },
          values: { type: "array", items: { type: "number" } },
        },
      },
    },
    required: ["chartType", "data"],
  },
}

// Frontend handler renders the component
useCopilotAction({
  name: "renderChart",
  handler: async ({ chartType, data }) => {
    renderChartComponent(chartType, data)
    return "Chart rendered successfully"
  },
})
```

---

## ActivityMessage as Generative UI

`ActivityMessage` is the most structured generative UI primitive built into the
AG-UI message model. It enables live, updateable UI for any custom concept:

```typescript
interface ActivityMessage {
  id: string
  role: "activity"
  activityType: string           // "PLAN", "SEARCH", "SCRAPE", or any custom type
  content: Record<string, any>   // arbitrary structured payload
}
```

**Properties:**
- **Frontend-only** — never forwarded to the agent/LLM
- **Streamable** — update content live via `ACTIVITY_DELTA`
- **Customizable** — define your own `activityType` and `content` structure
- **Persistent** — stored as a durable message, can be restored on reconnect

---

## Protocol Layer Relationship

```
┌──────────────────────────────────────────────┐
│            User-Facing Application            │
│   Renders generative UI (A2UI, JSON-UI, etc.) │
└──────────────────┬───────────────────────────┘
                   │ Custom/State/Activity events carrying UI payloads
┌──────────────────▼───────────────────────────┐
│              AG-UI Protocol                   │
│   Bi-directional runtime connection           │
│   (transport, event streaming, state sync)    │
└──────────────────┬───────────────────────────┘
                   │
┌──────────────────▼───────────────────────────┐
│              Agent Backend                    │
│   Generates UI specs (A2UI, JSON-UI, MCP-UI)  │
└──────────────────────────────────────────────┘
```

AG-UI provides the **transport and lifecycle** layer. Generative UI specs
define the **payload format** carried by that transport.

---

## Custom Generative UI

Developers can define their own generative UI standards using the `CUSTOM`
event:

```typescript
// Define a custom card spec
{
  type: EventType.CUSTOM,
  name: "my-app:card",
  value: {
    variant: "product",
    title: "Rust Programming Language",
    price: "$29.99",
    image: "https://...",
    actions: [
      { label: "Add to Cart", action: "add_to_cart", productId: "rust-book" }
    ]
  }
}
```

The `CUSTOM` event's `name` should be namespaced (e.g., `myapp:component-type`)
to avoid collisions with spec-defined events.
