//! Settings, skills and data commands.

use serde::Serialize;
use tauri::State;

use crate::error::{CmdError, CmdResult};
use crate::settings::AppSettings;
use crate::skills::SkillInfo;
use crate::state::AppState;
use crate::storage::repo;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub home: String,
}

#[tauri::command]
pub fn get_app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo { version: env!("CARGO_PKG_VERSION").into(), home: state.home.root().display().to_string() }
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.settings.get()
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> CmdResult<AppSettings> {
    // Server and skill toggles have their own commands; keep the stored ones.
    let current = state.settings.get();
    let next = AppSettings {
        disabled_skills: current.disabled_skills,
        enabled_plugin_servers: current.enabled_plugin_servers,
        plugin_auto_approve: current.plugin_auto_approve,
        ..settings
    };
    state.settings.set(next).map_err(CmdError::internal)
}

#[tauri::command]
pub fn list_skills(state: State<'_, AppState>) -> Vec<SkillInfo> {
    state.skills()
}

#[tauri::command]
pub fn set_skill_enabled(state: State<'_, AppState>, id: String, enabled: bool) -> CmdResult<Vec<SkillInfo>> {
    state
        .settings
        .update(|s| {
            s.disabled_skills.retain(|x| x != &id);
            if !enabled {
                s.disabled_skills.push(id.clone());
            }
        })
        .map_err(CmdError::internal)?;
    Ok(state.skills())
}

/// Open a folder under `~/.sarvam` (`root`, `skills`, `plugins`, `exports`).
#[tauri::command]
pub fn open_sarvam_folder(state: State<'_, AppState>, which: String) -> CmdResult<()> {
    let p = match which.as_str() {
        "root" => state.home.root().to_path_buf(),
        "skills" => state.home.skills(),
        "plugins" => state.home.plugins(),
        "exports" => state.home.exports(),
        _ => return Err(CmdError::invalid("unknown folder")),
    };
    std::fs::create_dir_all(&p).map_err(|e| CmdError::internal(e.to_string()))?;
    crate::commands::mcp::open_with_default_app(&p).map_err(|e| CmdError::internal(e.to_string()))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: String,
    pub threads: usize,
}

/// Write every thread with its messages to `~/.sarvam/exports/`.
#[tauri::command]
pub async fn export_chats(state: State<'_, AppState>) -> CmdResult<ExportResult> {
    let dir = state.home.exports();
    let data = state
        .db
        .call(|c| {
            let threads = repo::list_threads(c)?;
            let mut out = Vec::new();
            for t in &threads {
                out.push(serde_json::json!({"thread": t, "messages": repo::get_messages(c, &t.id)?}));
            }
            Ok(out)
        })
        .await?;
    let count = data.len();
    let path = dir.join(format!("sarvam-chats-{}.json", repo::now_ms()));
    let text = serde_json::to_string_pretty(&serde_json::json!({"version": 1, "threads": data})).map_err(|e| CmdError::internal(e.to_string()))?;
    tokio::task::spawn_blocking({
        let path = path.clone();
        move || -> std::io::Result<()> {
            std::fs::create_dir_all(&dir)?;
            std::fs::write(&path, text)
        }
    })
    .await
    .map_err(|e| CmdError::internal(e.to_string()))?
    .map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(ExportResult { path: path.display().to_string(), threads: count })
}

#[tauri::command]
pub async fn delete_all_chats(state: State<'_, AppState>) -> CmdResult<usize> {
    if state.active_runs() > 0 {
        return Err(CmdError::invalid("stop the running reply first"));
    }
    Ok(state.db.call(|c| Ok(c.execute("DELETE FROM threads", [])?)).await?)
}
