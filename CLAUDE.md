# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

A Rust implementation of the [AG-UI protocol](https://docs.ag-ui.com) — an event-based protocol for streaming structured events from AI agents to frontends. Cargo workspace, edition 2024, MSRV 1.85.

Wire compatibility with the official TypeScript and Python SDKs is the primary constraint. `references/ag-ui/` is a vendored checkout of the upstream repo (TS/Python SDKs, dojo app, spec) — read it to resolve any question about wire format or ordering rules; do not edit it.

`docs/spec/` (00–13, one file per area) is a local copy of the official spec at <https://docs.ag-ui.com/concepts/architecture> and its sibling pages. It is a snapshot, not the source of truth: re-check it against the live docs periodically and when a protocol question turns up an inconsistency, and update the copy rather than working around it.

## Commands

```sh
cargo test --workspace --all-features
```

```sh
cargo test -p ag-ui-server --test pipeline -- verifier_rejects_out_of_order
```

CI (`.github/workflows/ci.yml`) gates on all of: `cargo fmt --all --check`, `cargo clippy --workspace --all-features -- -D warnings`, `cargo test --workspace --all-features`, `cargo test -p ag-ui-server` (no default features — the `axum` feature must stay optional), `cargo doc --workspace --all-features --no-deps` with `RUSTDOCFLAGS=-D warnings`, `cargo check` on 1.85, and `cargo package` dry-runs for both crates.

## Architecture

Two crates, strictly layered:

- **`ag-ui-protocol`** — pure data types, serde only, no runtime deps. All 33 events (`events.rs`), messages (`message.rs`), `RunAgentInput`/`Interrupt`/`ResumeEntry` (`input.rs`), `AgentCapabilities` (`capabilities.rs`).
- **`ag-ui-server`** — async runtime over tokio: `Agent` trait, pipeline, verifier, emitter, SSE encoder, optional Axum integration.

### Request flow

`axum.rs` (`agent_router`) → `pipeline.rs` (`run_agent`) → your `Agent::run` → `EventEmitter` (mpsc) → `EventVerifier` → SSE frames.

`run_agent` spawns the agent on a tokio task and returns a `Stream<Item = Event>`. It — not the agent — emits `RUN_STARTED` up front and `RUN_FINISHED`/`RUN_ERROR` at the end, derived from the returned `RunOutcome` or `AgentError`. Agent implementations must never emit lifecycle events themselves.

Every event passes through `EventVerifier::check`. A violation replaces the offending event with a terminal `RUN_ERROR` carrying code `AGUI_PROTOCOL_VIOLATION`, and the stream ends there. `verify.rs` is a deliberate direct port of `references/ag-ui/.../packages/client/src/verify/verify.ts` — keep it structurally aligned with that file rather than refactoring it into something more idiomatic.

### Design invariants worth preserving

- **Typed handles over raw emits.** `start_text_message()` / `start_tool_call()` return `TextMessageHandle` / `ToolCallHandle`; `end(self)` consumes the handle so an invalid sequence is hard to write. New streamed event families should follow this shape.
- **Serialization contract**: camelCase fields, `SCREAMING_SNAKE_CASE` `type` discriminators on events, lowercase `role` discriminators on messages, `None` omitted (`skip_serializing_if`). Single-variant enums like `ToolResultRole` exist to pin literal role strings in the wire format.
- **`ag-ui-protocol` gains no runtime dependencies.** Anything async, tokio-flavored, or HTTP-flavored belongs in `ag-ui-server`.
- **`axum` is an optional feature.** Nothing outside `src/axum.rs` may reference it; `run_agent` must stay usable with any HTTP framework.

## Testing

Unit tests live inline (`#[cfg(test)]`); everything else is in `crates/*/tests/`. Property tests (proptest) are the bulk of the suite and cover serde round-trips, encoder output, verifier ordering, and pipeline framing. `wire.rs` asserts exact JSON against the reference SDKs. `e2e_client.rs` and `axum_router.rs` drive the real Axum stack over HTTP.

Changes to event types or ordering rules should extend the corresponding `proptest_*.rs` file, and any wire-format change needs a matching exact-JSON assertion in `crates/ag-ui-protocol/tests/wire.rs`.

## Specs and plans

Feature work is tracked as kiro specs in `.kiro/specs/<feature>/` (`requirements.md` in EARS format, `design.md`, `tasks.md`). Detailed implementation plans live in `docs/superpowers/plans/`; a kiro hook instructs agents to read the relevant plan before implementing a task.

`website/` is a static site deployed to GitHub Pages by `.github/workflows/deploy-website.yml` — unrelated to the crates.
