//! Files dropped into the composer.

use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;
use tauri::State;

use crate::attachments;
use crate::error::{CmdError, CmdResult};
use crate::shell::changes::{FileChange, UndoResult};
use crate::state::AppState;
use crate::storage::repo::Attachment;

/// One dropped path: the parsed file or why it couldn't be read.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DroppedFile {
    pub path: String,
    pub attachment: Option<Attachment>,
    pub error: Option<String>,
}

/// Parse files the user dropped on the window. Only paths from a real drop
/// are read. Parsed text stays in the backend; the UI gets ids to send.
#[tauri::command]
pub async fn read_dropped_files(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<Vec<DroppedFile>> {
    if paths.len() > attachments::MAX_FILES {
        return Err(CmdError::invalid(format!("Drop at most {} files at a time", attachments::MAX_FILES)));
    }
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    // The window's drop event and the UI's request race; give the event a moment.
    for _ in 0..20 {
        if paths.iter().all(|p| state.is_dropped(p)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        let shown = p.display().to_string();
        if !state.is_dropped(&p) {
            out.push(DroppedFile { path: shown, attachment: None, error: Some("Drop the file onto the window to attach it.".into()) });
            continue;
        }
        let path = p.clone();
        let parsed = tokio::task::spawn_blocking(move || attachments::parse_file(&path))
            .await
            .map_err(|e| CmdError::internal(e.to_string()))?;
        match parsed {
            Ok(a) => {
                state.stash_attachment(a.clone());
                out.push(DroppedFile { path: shown, attachment: Some(a), error: None });
            }
            Err(e) => out.push(DroppedFile { path: shown, attachment: None, error: Some(e) }),
        }
    }
    Ok(out)
}

/// Only files the computer tools touched, or anything in the scratch
/// folders, may be opened from the UI.
fn allowed_path(state: &AppState, path: &str) -> CmdResult<PathBuf> {
    let p = PathBuf::from(path);
    if !p.is_absolute() {
        return Err(CmdError::invalid("path must be absolute"));
    }
    let in_work = p.starts_with(state.home.work()) && !p.components().any(|c| matches!(c, std::path::Component::ParentDir));
    if !(in_work || state.touched.contains(&p)) {
        return Err(CmdError::invalid("Only files Sarvam created or used in this session can be opened here."));
    }
    if !p.exists() {
        return Err(CmdError::new("notFound", format!("{} no longer exists", p.display())));
    }
    Ok(p)
}

/// Open a file in a text editor. Never runs it, even for scripts.
#[tauri::command]
pub fn open_in_editor(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let p = allowed_path(&state, &path)?;
    if p.is_dir() {
        return reveal(&p);
    }
    #[cfg(windows)]
    let r = std::process::Command::new("notepad.exe").arg(&p).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-t").arg(&p).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(&p).spawn();
    r.map(|_| ()).map_err(|e| CmdError::internal(format!("can't open {}: {e}", p.display())))
}

/// Show a file in the system file manager.
#[tauri::command]
pub fn reveal_path(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let p = allowed_path(&state, &path)?;
    reveal(&p)
}

fn reveal(p: &std::path::Path) -> CmdResult<()> {
    #[cfg(windows)]
    let r = {
        let mut c = std::process::Command::new("explorer.exe");
        if p.is_dir() {
            c.arg(p);
        } else {
            c.arg(format!("/select,{}", p.display()));
        }
        c.spawn()
    };
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg("-R").arg(p).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(if p.is_dir() { p } else { p.parent().unwrap_or(p) }).spawn();
    r.map(|_| ()).map_err(|e| CmdError::internal(format!("can't show {}: {e}", p.display())))
}

/// Files changed by write_file / edit_file in a chat.
#[tauri::command]
pub async fn list_file_changes(state: State<'_, AppState>, thread_id: String) -> CmdResult<Vec<FileChange>> {
    Ok(state.db.call(move |c| crate::shell::changes::list(c, &thread_id)).await?)
}

/// Undo one reply's file changes. Without `force`, files changed again since
/// are reported and nothing is undone.
#[tauri::command]
pub async fn undo_file_changes(
    state: State<'_, AppState>,
    thread_id: String,
    user_message_id: String,
    force: bool,
) -> CmdResult<UndoResult> {
    if state.active_runs() > 0 {
        return Err(CmdError::invalid("Wait for the reply to finish, or stop it, before undoing."));
    }
    let r = state.db.call(move |c| crate::shell::changes::undo(c, &thread_id, &user_message_id, force)).await?;
    for p in &r.restored {
        state.touched.add(std::path::Path::new(p));
    }
    Ok(r)
}

/// Forget a parsed file the user removed from the composer.
#[tauri::command]
pub fn discard_attachment(state: State<'_, AppState>, id: String) {
    state.discard_attachment(&id);
}
