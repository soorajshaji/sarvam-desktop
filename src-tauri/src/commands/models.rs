//! `list_models`: chat models from `/v2/models`, cached in `AppState`.

use sarvam_sdk::ModelInfo;
use tauri::State;

use crate::error::{CmdError, CmdResult};
use crate::state::AppState;

#[tauri::command]
pub async fn list_models(state: State<'_, AppState>, refresh: Option<bool>) -> CmdResult<Vec<ModelInfo>> {
    let cached = state.cached_models();
    if !cached.is_empty() && !refresh.unwrap_or(false) {
        return Ok(cached);
    }
    let client = state.client().ok_or_else(CmdError::no_key)?;
    let models: Vec<ModelInfo> = client.list_models().await?.into_iter().filter(ModelInfo::is_chat).collect();
    state.set_models(models.clone());
    Ok(models)
}
