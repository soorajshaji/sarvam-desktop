//! Code graph status, re-detection and one-click install.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::State;

use crate::codegraph::{install, GraphInfo, Manager, Status};
use crate::error::{CmdError, CmdResult};
use crate::state::AppState;
use crate::storage::repo;

/// Build or update `folder`'s graph in the background.
pub fn ensure_in_background(m: &Arc<Manager>, folder: Option<&str>) {
    let Some(folder) = folder.map(PathBuf::from).filter(|p| p.is_dir()) else { return };
    let m = m.clone();
    tauri::async_runtime::spawn(async move {
        m.ensure(&folder).await;
    });
}

/// Every project folder, checked again (after codegraph was installed).
async fn ensure_all(state: &AppState) -> CmdResult<()> {
    for p in state.db.call(|c| repo::list_projects(c)).await? {
        ensure_in_background(&state.codegraph, p.folder.as_deref());
    }
    Ok(())
}

/// The graph of a project's folder. `None` when the project has no folder.
/// Starts the first check of this session in the background.
#[tauri::command]
pub async fn get_codegraph_status(state: State<'_, AppState>, project_id: String) -> CmdResult<Option<GraphInfo>> {
    let project = state.db.call(move |c| repo::get_project(c, &project_id)).await?;
    let Some(folder) = project.and_then(|p| p.folder).map(PathBuf::from) else { return Ok(None) };
    let info = state.codegraph.info(&folder);
    if info.status == Status::Unknown {
        ensure_in_background(&state.codegraph, folder.to_str());
        return Ok(Some(GraphInfo { status: Status::Indexing, ..info }));
    }
    Ok(Some(info))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeGraphInstall {
    pub installed: bool,
    pub version: Option<String>,
    pub location: Option<String>,
}

fn install_info(m: &Manager) -> CodeGraphInstall {
    let b = m.backend();
    CodeGraphInstall {
        installed: b.is_some(),
        version: b.as_ref().map(|b| b.version().to_string()),
        location: b.map(|b| b.location()),
    }
}

/// Look for codegraph again (after installing it in a terminal) and index
/// project folders if it's there now.
#[tauri::command]
pub async fn recheck_codegraph(state: State<'_, AppState>) -> CmdResult<CodeGraphInstall> {
    if state.codegraph.recheck().await {
        ensure_all(&state).await?;
    }
    Ok(install_info(&state.codegraph))
}

/// Download the pinned codegraph release, verify it and install it into
/// `%LOCALAPPDATA%\codegraph\current`. Progress goes over `on_progress`.
#[tauri::command]
pub async fn install_codegraph(state: State<'_, AppState>, on_progress: Channel<install::Progress>) -> CmdResult<CodeGraphInstall> {
    let target = install::target().map_err(CmdError::invalid)?;
    let lad = crate::codegraph::cli::local_app_data().ok_or_else(|| CmdError::internal("LOCALAPPDATA is not set"))?;
    let root = crate::codegraph::cli::install_root(&lad);
    // Sarvam's own codegraph servers hold files that are about to be replaced.
    state.codegraph.shutdown().await;
    let client = install::client().map_err(CmdError::internal)?;
    let progress = move |p: install::Progress| {
        let _ = on_progress.send(p);
    };
    install::install(&client, install::RELEASES, target, &root, &progress).await.map_err(|e| CmdError::new("install", e))?;
    if !state.codegraph.recheck().await {
        return Err(CmdError::new("install", "codegraph was installed but doesn't start. Try installing it from a terminal instead."));
    }
    ensure_all(&state).await?;
    Ok(install_info(&state.codegraph))
}
