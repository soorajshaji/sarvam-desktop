//! Local MCP host: stdio servers from `mcp.json`, adapted into agent tools
//! behind an approval gate.

pub mod approval;
pub use sarvam_agent_kit::mcp::{adapter, config, manager};

pub use approval::{ApprovalGate, Approvals};
pub use manager::{ConnectedTool, McpManager, McpStatus, ServerStatus};

