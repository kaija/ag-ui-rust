# ag-ui-protocol

Wire-compatible Rust data types for the [AG-UI (Agent-User Interaction) protocol](https://docs.ag-ui.com).

This crate provides strongly-typed, serde-ready definitions for the entire AG-UI event surface without pulling in any async runtime or transport layer. Use it as the foundation for building AG-UI servers, clients, or middleware in Rust.

## Features

- All **33 protocol event types** as a single `Event` enum with `#[serde(tag = "type")]` discrimination
- **7 message roles** (Developer, System, Assistant, User, Tool, Activity, Reasoning) with multimodal content support
- **`RunAgentInput`** — the full request payload clients POST to start an agent run
- **`AgentCapabilities`** — 11 capability categories for discovery and negotiation
- **Wire-compatible serialization**: camelCase fields, SCREAMING_SNAKE_CASE event tags, lowercase role tags, `None` fields omitted
- Zero runtime dependencies — only `serde` and `serde_json`

## Usage

Add to your `Cargo.toml`:

```toml
[dependencies]
ag-ui-protocol = "0.1"
```

### Deserialize an incoming event

```rust
use ag_ui_protocol::Event;

let json = r#"{"type":"TEXT_MESSAGE_CONTENT","messageId":"m1","delta":"hello"}"#;
let event: Event = serde_json::from_str(json).unwrap();
```

### Build a tool definition

```rust
use ag_ui_protocol::Tool;
use serde_json::json;

let tool = Tool {
    name: "search".into(),
    description: "Search the web".into(),
    parameters: Some(json!({
        "type": "object",
        "properties": { "query": { "type": "string" } }
    })),
    metadata: None,
};
```

### Construct agent input

```rust
use ag_ui_protocol::RunAgentInput;

let input: RunAgentInput = serde_json::from_str(r#"{
    "threadId": "t1",
    "runId": "r1",
    "messages": [],
    "tools": [],
    "context": [],
    "state": null,
    "forwardedProps": {}
}"#).unwrap();
```

## Compatibility

Serialization output is byte-for-byte compatible with the official TypeScript (`@ag-ui/core`) and Python SDKs. The crate includes property-based tests (proptest) to verify round-trip fidelity.

## License

MIT
