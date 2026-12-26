//! Plugin marketplace commands.

use std::sync::Arc;

use serde::Serialize;
use tauri::State;

use crate::error::{CmdError, CmdResult};
use crate::plugins::{InstalledView, MarketplaceView};
use crate::state::AppState;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginsOverview {
    pub marketplaces: Vec<MarketplaceView>,
    pub installed: Vec<InstalledView>,
}

fn overview(state: &AppState) -> PluginsOverview {
    PluginsOverview { marketplaces: state.plugins.marketplaces(), installed: state.plugins.installed_views() }
}

/// Plugin MCP servers may have changed: refresh and restart MCP in the background.
fn refresh_mcp(state: &AppState) {
    state.sync_plugin_servers();
    let mcp: Arc<_> = state.mcp.clone();
    tauri::async_runtime::spawn(async move {
        mcp.reload().await;
    });
}

#[tauri::command]
pub fn list_plugins(state: State<'_, AppState>) -> PluginsOverview {
    overview(&state)
}

#[tauri::command]
pub async fn add_marketplace(state: State<'_, AppState>, spec: String) -> CmdResult<PluginsOverview> {
    state.plugins.add_marketplace(&spec).await.map_err(CmdError::invalid)?;
    Ok(overview(&state))
}

#[tauri::command]
pub async fn update_marketplace(state: State<'_, AppState>, name: String) -> CmdResult<PluginsOverview> {
    state.plugins.update_marketplace(&name).await.map_err(CmdError::invalid)?;
    Ok(overview(&state))
}

#[tauri::command]
pub async fn remove_marketplace(state: State<'_, AppState>, name: String) -> CmdResult<PluginsOverview> {
    state.plugins.remove_marketplace(&name).await.map_err(CmdError::invalid)?;
    refresh_mcp(&state);
    Ok(overview(&state))
}

#[tauri::command]
pub async fn install_plugin(state: State<'_, AppState>, plugin: String, marketplace: String) -> CmdResult<PluginsOverview> {
    state.plugins.install(&plugin, &marketplace).await.map_err(CmdError::invalid)?;
    refresh_mcp(&state);
    Ok(overview(&state))
}

#[tauri::command]
pub async fn uninstall_plugin(state: State<'_, AppState>, id: String) -> CmdResult<PluginsOverview> {
    state.plugins.uninstall(&id).await.map_err(CmdError::invalid)?;
    refresh_mcp(&state);
    Ok(overview(&state))
}

#[tauri::command]
pub async fn update_plugin(state: State<'_, AppState>, id: String) -> CmdResult<PluginsOverview> {
    state.plugins.update_plugin(&id).await.map_err(CmdError::invalid)?;
    refresh_mcp(&state);
    Ok(overview(&state))
}

#[tauri::command]
pub async fn set_plugin_enabled(state: State<'_, AppState>, id: String, enabled: bool) -> CmdResult<PluginsOverview> {
    state.plugins.set_enabled(&id, enabled).await.map_err(CmdError::invalid)?;
    refresh_mcp(&state);
    Ok(overview(&state))
}
