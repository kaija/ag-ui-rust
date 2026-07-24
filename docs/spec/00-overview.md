# AG-UI Protocol — Overview

Source: https://docs.ag-ui.com/introduction

## What is AG-UI?

AG-UI (Agent–User Interaction Protocol) is an **open**, **lightweight**,
**event-based** protocol that standardizes how AI agents connect to user-facing
applications. It provides a general-purpose, bi-directional connection between
any agentic backend and a user-facing frontend application.

AG-UI standardizes how agent state, UI intents, and user interactions flow
between the model/agent runtime and frontend applications.

## Design Goals

- Ship reliable, debuggable, user-friendly agentic features fast
- Focus on application needs; avoid complex ad-hoc wiring
- Build on top of foundational web protocols (HTTP, WebSockets)
- Bridge traditional client-server architectures and the dynamic, stateful
  nature of AI agents

## Why Agentic Apps Need AG-UI

Traditional REST/GraphQL APIs break down for agentic applications because agents:

- Are **long-running** and **stream** intermediate work (often across multi-turn sessions)
- Are **nondeterministic** and can control application UI nondeterministically
- Mix **structured + unstructured I/O** (text, voice, tool calls, state updates)
- Require user-interactive **composition** (sub-agents, recursive calls)

## Agentic Protocol Landscape

AG-UI is one of three complementary open agentic protocols:

| Layer | Protocol | Purpose |
|-------|----------|---------|
| Agent ↔ User Interaction | **AG-UI** | Open, event-based standard connecting agents to user-facing applications — enabling real-time, multimodal, interactive experiences |
| Agent ↔ Tools & Data | **MCP** (Model Context Protocol) | Open standard for agents to securely connect to external systems — tools, workflows, data sources |
| Agent ↔ Agent | **A2A** (Agent to Agent) | Open standard for agents to coordinate and share work across distributed systems |

A single agent can and often does use all three protocols simultaneously.

## Generative UI Integration

AG-UI natively supports all major generative UI specifications:

| Specification | Origin | Purpose |
|---------------|--------|---------|
| **A2UI** | Google | Declarative, LLM-friendly Generative UI spec; JSONL-based and streaming |
| **Open-JSON-UI** | OpenAI | Open standardization of OpenAI's declarative Generative UI schema |
| **MCP-UI** | Microsoft + Shopify | Fully open, iframe-based Generative UI standard extending MCP |

> **Note:** AG-UI is not itself a generative UI spec — it is a **User Interaction
> protocol** providing the bi-directional runtime connection. Developers can also
> define their own custom generative UI standards on top of AG-UI.

## Transport Support

AG-UI is transport-agnostic. Supported mechanisms include:

- **HTTP SSE** (Server-Sent Events) — text-based streaming, easy to debug
- **HTTP binary protocol** — highly performant, robust binary serialization
- **WebSockets** — persistent bidirectional connections
- **Webhooks** — async push notifications

## Supported Integrations (as of July 2026)

### Agent Frameworks (1st Party)
LangGraph, CrewAI, Microsoft Agent Framework, Google ADK, AWS Strands Agents,
AWS Bedrock AgentCore, Mastra, Pydantic AI, Agno, LlamaIndex, AG2

### Community SDKs
Kotlin, Golang, Dart, Java, **Rust** (community)

### Clients
CopilotKit (1st party), Terminal + Agent (community)
