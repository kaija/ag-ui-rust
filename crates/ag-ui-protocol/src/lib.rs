//! Data types for the AG-UI (Agent-User Interaction) protocol.
//!
//! Wire-compatible with the official TypeScript and Python SDKs:
//! camelCase fields, SCREAMING_SNAKE_CASE `type` discriminators on events,
//! lowercase `role` discriminators on messages, and `None` fields omitted.

pub mod message;
pub use message::*;

pub mod input;
pub use input::*;

pub mod events;
pub use events::*;

pub mod capabilities;
pub use capabilities::*;
