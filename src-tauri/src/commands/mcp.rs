//! MCP status and config commands.

use serde::Serialize;
use tauri::State;

use crate::error::{CmdError, CmdResult};
use crate::mcp::config;
use crate::mcp::McpStatus;
use crate::state::AppState;

#[tauri::command]
pub fn get_mcp_status(state: State<'_, AppState>) -> McpStatus {
    state.mcp.status()
}

/// Restart every server from the current `mcp.json`.
#[tauri::command]
pub async fn reload_mcp(state: State<'_, AppState>) -> CmdResult<McpStatus> {
    state.sync_plugin_servers();
    let mcp = state.mcp.clone();
    Ok(mcp.reload().await)
}

async fn reloaded(state: &AppState) -> McpStatus {
    state.sync_plugin_servers();
    state.mcp.clone().reload().await
}

fn plugin_of(state: &AppState, server: &str) -> Option<String> {
    state.mcp.status().servers.into_iter().find(|s| s.name == server).and_then(|s| s.plugin)
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewServer {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
}

/// Add a stdio server to `mcp.json`, then reload.
#[tauri::command]
pub async fn add_mcp_server(state: State<'_, AppState>, server: NewServer) -> CmdResult<McpStatus> {
    let cfg = config::ServerConfig {
        command: Some(server.command.trim().to_string()),
        args: server.args.into_iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect(),
        env: server.env,
        ..Default::default()
    };
    config::add_server(state.mcp.config_path(), &server.name, &cfg).map_err(CmdError::invalid)?;
    Ok(reloaded(&state).await)
}

#[tauri::command]
pub async fn remove_mcp_server(state: State<'_, AppState>, name: String) -> CmdResult<McpStatus> {
    if plugin_of(&state, &name).is_some() {
        return Err(CmdError::invalid("this server comes from a plugin; disable or uninstall the plugin instead"));
    }
    config::remove_server(state.mcp.config_path(), &name).map_err(CmdError::invalid)?;
    Ok(reloaded(&state).await)
}

/// Turn a server on or off. Plugin servers are tracked in settings.
#[tauri::command]
pub async fn set_mcp_server_enabled(state: State<'_, AppState>, name: String, enabled: bool) -> CmdResult<McpStatus> {
    if plugin_of(&state, &name).is_some() {
        state
            .settings
            .update(|s| {
                s.enabled_plugin_servers.retain(|k| k != &name);
                if enabled {
                    s.enabled_plugin_servers.push(name.clone());
                }
            })
            .map_err(CmdError::internal)?;
    } else {
        config::set_disabled(state.mcp.config_path(), &name, !enabled).map_err(CmdError::invalid)?;
    }
    Ok(reloaded(&state).await)
}

/// Let one tool run without asking (or ask again).
#[tauri::command]
pub async fn set_mcp_tool_auto_approve(state: State<'_, AppState>, server: String, tool: String, allow: bool) -> CmdResult<McpStatus> {
    if plugin_of(&state, &server).is_some() {
        state
            .settings
            .update(|s| {
                let list = s.plugin_auto_approve.entry(server.clone()).or_default();
                list.retain(|t| t != &tool);
                if allow {
                    list.push(tool.clone());
                }
            })
            .map_err(CmdError::internal)?;
    } else {
        config::set_auto_approve(state.mcp.config_path(), &server, &tool, allow).map_err(CmdError::invalid)?;
    }
    state.sync_plugin_servers();
    state.mcp.patch_auto_approve(&server, &tool, allow);
    Ok(state.mcp.status())
}

/// Open `mcp.json` in the OS default editor (creating it if needed).
#[tauri::command]
pub fn open_mcp_config(state: State<'_, AppState>) -> CmdResult<()> {
    let path = state.mcp.config_path().to_path_buf();
    config::ensure_config_file(&path).map_err(|e| CmdError::internal(e.to_string()))?;
    open_with_default_app(&path).map_err(|e| CmdError::internal(format!("could not open {}: {e}", path.display())))
}

pub fn open_with_default_app(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("rundll32.exe");
        // Opens with the file's associated app; .json without an
        // association falls back to the "Open with" dialog.
        c.args(["url.dll,FileProtocolHandler"]).arg(path).creation_flags(0x0800_0000);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.args(["-t"]).arg(path);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    cmd.spawn().map(|_| ())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub imported: Vec<String>,
    pub source: String,
    pub status: McpStatus,
}

/// Merge `mcpServers` from Claude Desktop's config (existing names are kept),
/// then reload.
#[tauri::command]
pub async fn import_claude_config(state: State<'_, AppState>) -> CmdResult<ImportResult> {
    let claude = config::claude_config_path().ok_or_else(|| CmdError::internal("cannot locate Claude Desktop's config"))?;
    if !claude.exists() {
        return Err(CmdError::new("notFound", format!("Claude Desktop config not found at {}", claude.display())));
    }
    let ours = state.mcp.config_path().to_path_buf();
    let src = claude.clone();
    let imported = tokio::task::spawn_blocking(move || config::import_claude(&ours, &src))
        .await
        .map_err(|e| CmdError::internal(e.to_string()))?
        .map_err(CmdError::invalid)?;
    let mcp = state.mcp.clone();
    let status = if imported.is_empty() { mcp.status() } else { mcp.reload().await };
    Ok(ImportResult { imported, source: claude.display().to_string(), status })
}
