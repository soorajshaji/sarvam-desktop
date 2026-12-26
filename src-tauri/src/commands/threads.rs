//! Thread, project and search commands.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::commands::codegraph::ensure_in_background;
use crate::error::{CmdError, CmdResult};
use crate::state::AppState;
use crate::storage::repo::{self, MessageRow, ProjectPatch, ProjectRow, SearchHit, ThreadRow};

/// Chats returned per search.
const SEARCH_LIMIT: usize = 40;
const MAX_QUERY_CHARS: usize = 200;

#[tauri::command]
pub async fn list_threads(state: State<'_, AppState>) -> CmdResult<Vec<ThreadRow>> {
    Ok(state.db.call(|c| repo::list_threads(c)).await?)
}

#[tauri::command]
pub async fn get_messages(state: State<'_, AppState>, thread_id: String) -> CmdResult<Vec<MessageRow>> {
    Ok(state.db.call(move |c| repo::get_messages(c, &thread_id)).await?)
}

#[tauri::command]
pub async fn delete_thread(state: State<'_, AppState>, thread_id: String) -> CmdResult<bool> {
    Ok(state.db.call(move |c| repo::delete_thread(c, &thread_id)).await?)
}

#[tauri::command]
pub async fn rename_thread(state: State<'_, AppState>, thread_id: String, title: String) -> CmdResult<()> {
    Ok(state.db.call(move |c| repo::rename_thread(c, &thread_id, &title)).await?)
}

/// Move a chat into a project, or out of it with `project_id: null`.
#[tauri::command]
pub async fn set_thread_project(state: State<'_, AppState>, thread_id: String, project_id: Option<String>) -> CmdResult<()> {
    Ok(state.db.call(move |c| repo::set_thread_project(c, &thread_id, project_id.as_deref())).await?)
}

/// Full-text search over chat titles and messages.
#[tauri::command]
pub async fn search_chats(state: State<'_, AppState>, query: String) -> CmdResult<Vec<SearchHit>> {
    let q: String = query.chars().take(MAX_QUERY_CHARS).collect();
    Ok(state.db.call(move |c| repo::search(c, &q, SEARCH_LIMIT)).await?)
}

/// Show the system folder picker. `None` when the user cancels.
async fn choose_folder(app: &AppHandle, title: &str) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app.dialog().file().set_title(title);
    if let Some(w) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&w);
    }
    dialog.pick_folder(move |p| {
        let _ = tx.send(p);
    });
    rx.await.ok().flatten().and_then(|p| p.into_path().ok())
}

/// Pick a folder and return its path (for changing a project's folder).
#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Option<String> {
    choose_folder(&app, "Choose a folder").await.map(|p| p.display().to_string())
}

/// Pick a folder and open it as a project: the existing project for that
/// folder, or a new one named after it. `None` when the user cancels.
#[tauri::command]
pub async fn open_project_folder(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Option<ProjectRow>> {
    let Some(folder) = choose_folder(&app, "Open a folder as a project").await else { return Ok(None) };
    let p = state.db.call(move |c| repo::project_for_folder(c, &folder)).await?;
    ensure_in_background(&state.codegraph, p.folder.as_deref());
    Ok(Some(p))
}

#[tauri::command]
pub async fn list_projects(state: State<'_, AppState>) -> CmdResult<Vec<ProjectRow>> {
    Ok(state.db.call(|c| repo::list_projects(c)).await?)
}

#[tauri::command]
pub async fn create_project(state: State<'_, AppState>, project: ProjectPatch) -> CmdResult<ProjectRow> {
    let p = state.db.call(move |c| repo::create_project(c, project)).await?;
    ensure_in_background(&state.codegraph, p.folder.as_deref());
    Ok(p)
}

#[tauri::command]
pub async fn update_project(state: State<'_, AppState>, id: String, project: ProjectPatch) -> CmdResult<ProjectRow> {
    let (before, p) = state
        .db
        .call(move |c| {
            let before = repo::get_project(c, &id)?.and_then(|p| p.folder);
            Ok((before, repo::update_project(c, &id, project)?))
        })
        .await?;
    let changed = match (&before, &p.folder) {
        (Some(a), Some(b)) => !repo::same_folder(a, b),
        (None, Some(_)) => true,
        _ => false,
    };
    if changed {
        if let Some(old) = &before {
            state.codegraph.stop(std::path::Path::new(old)).await;
        }
        ensure_in_background(&state.codegraph, p.folder.as_deref());
    }
    Ok(p)
}

/// Delete a project. Its chats stay and move out of the project.
#[tauri::command]
pub async fn delete_project(state: State<'_, AppState>, id: String) -> CmdResult<bool> {
    if id.trim().is_empty() {
        return Err(CmdError::invalid("project id is empty"));
    }
    let (folder, deleted) = state
        .db
        .call(move |c| Ok((repo::get_project(c, &id)?.and_then(|p| p.folder), repo::delete_project(c, &id)?)))
        .await?;
    // The index on the drive is kept; only its server stops.
    if let Some(f) = folder {
        state.codegraph.stop(std::path::Path::new(&f)).await;
    }
    Ok(deleted)
}
