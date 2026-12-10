//! The MCP protocol for wubble's agent sessions, revision 2026-07-28 (docs/research/mcp-server.md
//! sections 0, 3 and 4), and the pure parts of the relay. Pure: bytes and values in, values out.
//! The relay (`src/bin/wubble-mcp`: MCP on stdio, Chrome's DevTools protocol on the browser's
//! socket) owns every effect; this library parses a line into [`Incoming`], builds the reply
//! line, and keeps the relay's tables and formats.
//!
//! - [`frame`]: newline-delimited JSON over a byte stream.
//! - [`tools`]: the v0 tool table as data (name, schema, annotations).
//! - [`activity`]: the log of the calls, one line each.
//! - [`call`]: a validated `tools/call` as one [`AgentCall`] value.
//! - [`server`]: `server/discover`, `tools/list`, `tools/call` and typed errors.
//! - [`session`]: which tabs each session owns, its sites, where the browser listens.
//! - [`snapshot`]: `read_page`'s items and `read_text`'s cap.
//! - [`keys`]: `press_key`'s chords.

pub mod activity;
pub mod call;
pub mod frame;
pub mod keys;
pub mod server;
pub mod session;
pub mod snapshot;
pub mod tools;

pub use call::{
    AgentCall, ButtonKind, Direction, DragTo, ElementRef, NavTarget, Offset, Secret, SessionId,
    TabId, WaitCondition,
};
pub use frame::{FrameError, LineFramer, encode_line};
pub use server::{
    CallId, Content, Era, INSTRUCTIONS, Incoming, LEGACY_VERSIONS, PROTOCOL_VERSION, Peer,
    RequestId, RpcError, ToolResult, handle_line, progress, tool_response, unavailable,
};
