//! API key management. The key is never returned to the UI.

use sarvam_sdk::{ChatRequest, Message, ReasoningSetting, SarvamClient, SarvamError};
use serde::Serialize;
use tauri::State;

use crate::error::{CmdError, CmdResult};
use crate::state::AppState;
use crate::storage::keyring::KeySource;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KeyStatus {
    pub has_key: bool,
    pub source: KeySource,
}

fn status(state: &AppState) -> KeyStatus {
    KeyStatus { has_key: state.client().is_some(), source: state.key_source() }
}

/// Check a key against the API: list models, then a 1-token chat request.
/// Only a 403 (or a network failure) rejects the key; quota and overload
/// errors mean the key itself is valid.
pub async fn validate_key(key: &str, base_url: Option<&str>) -> CmdResult<SarvamClient> {
    let key = key.trim();
    if key.is_empty() {
        return Err(CmdError::invalid("API key is empty"));
    }
    let mut b = SarvamClient::builder().api_key(key).max_retries(0);
    if let Some(u) = base_url {
        b = b.base_url(u);
    }
    let client = b.build()?;
    let models = client.list_models().await?;
    let model = models
        .iter()
        .find(|m| m.id == "sarvam-105b")
        .or_else(|| models.iter().find(|m| m.is_chat()))
        .map(|m| m.id.clone())
        .unwrap_or_else(|| "sarvam-105b".into());
    let mut req = ChatRequest::new(model, vec![Message::user("ping")], 1);
    req.reasoning_effort = ReasoningSetting::Off;
    match client.complete(req).await {
        Ok(_) | Err(SarvamError::Quota(_) | SarvamError::RateLimited(_) | SarvamError::Overloaded(_)) => Ok(client),
        Err(SarvamError::Auth(_)) => Err(CmdError::new("auth", "Sarvam rejected this API key (403).")),
        Err(e) => Err(e.into()),
    }
}

pub async fn save_key(state: &AppState, key: &str, base_url: Option<&str>) -> CmdResult<KeyStatus> {
    let client = validate_key(key, base_url).await?;
    state.secrets.set(key.trim()).map_err(|e| CmdError::new("keychain", e.to_string()))?;
    state.set_client(Some(client), KeySource::Keychain);
    Ok(status(state))
}

pub fn delete_key(state: &AppState, env_key: Option<String>) -> CmdResult<KeyStatus> {
    state.secrets.delete().map_err(|e| CmdError::new("keychain", e.to_string()))?;
    // Fall back to the env var if one is set.
    let env_client = env_key.filter(|k| !k.trim().is_empty()).and_then(|k| crate::state::build_client(&k));
    state.set_client(env_client, KeySource::Env);
    Ok(status(state))
}

#[tauri::command]
pub async fn save_api_key(state: State<'_, AppState>, key: String) -> CmdResult<KeyStatus> {
    save_key(&state, &key, None).await
}

#[tauri::command]
pub fn has_api_key(state: State<'_, AppState>) -> bool {
    state.client().is_some()
}

#[tauri::command]
pub fn get_key_source(state: State<'_, AppState>) -> KeyStatus {
    status(&state)
}

#[tauri::command]
pub fn delete_api_key(state: State<'_, AppState>) -> CmdResult<KeyStatus> {
    delete_key(&state, std::env::var(sarvam_sdk::client::API_KEY_ENV).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::storage::keyring::MemoryStore;
    use crate::storage::Db;

    async fn mock() -> sarvam_mock::MockServer {
        sarvam_mock::MockServer::start(sarvam_mock::MockConfig { latency_ms: 0 }).await
    }

    fn state() -> AppState {
        AppState::from_secrets(Db::open_in_memory().unwrap(), Arc::new(MemoryStore::default()), None)
    }

    #[tokio::test]
    async fn save_rejects_bad_key_and_stores_nothing() {
        let m = mock().await;
        let s = state();
        let err = save_key(&s, "bad", Some(&m.base_url)).await.unwrap_err();
        assert_eq!(err.kind, "auth");
        assert_eq!(s.secrets.get().unwrap(), None);
        assert!(s.client().is_none());
        assert_eq!(status(&s), KeyStatus { has_key: false, source: KeySource::None });
    }

    #[tokio::test]
    async fn save_accepts_valid_key_and_rebuilds_client() {
        let m = mock().await;
        let s = state();
        let st = save_key(&s, "  dev  ", Some(&m.base_url)).await.unwrap();
        assert_eq!(st, KeyStatus { has_key: true, source: KeySource::Keychain });
        assert_eq!(s.secrets.get().unwrap().as_deref(), Some("dev"));
        assert!(s.client().is_some());
        // The validation request used max_tokens 1.
        assert_eq!(m.chat_requests().last().unwrap()["max_tokens"], 1);
    }

    #[tokio::test]
    async fn empty_key_is_invalid() {
        let s = state();
        assert_eq!(save_key(&s, "   ", None).await.unwrap_err().kind, "invalidInput");
    }

    #[test]
    fn delete_falls_back_to_env() {
        let s = AppState::from_secrets(Db::open_in_memory().unwrap(), Arc::new(MemoryStore::with("kc")), None);
        assert_eq!(s.key_source(), KeySource::Keychain);
        let st = delete_key(&s, Some("envkey".into())).unwrap();
        assert_eq!(st, KeyStatus { has_key: true, source: KeySource::Env });
        let st = delete_key(&s, None).unwrap();
        assert_eq!(st, KeyStatus { has_key: false, source: KeySource::None });
    }
}
