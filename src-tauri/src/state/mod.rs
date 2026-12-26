//! Shared application state managed by Tauri.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use sarvam_sdk::models::FALLBACK_MAX_TOKENS;
use sarvam_sdk::{ModelInfo, SarvamClient};
use tokio_util::sync::CancellationToken;

use crate::mcp::manager::ExtraServer;
use crate::mcp::{Approvals, McpManager};
use crate::paths::SarvamPaths;
use crate::plugins::PluginStore;
use crate::settings::SettingsStore;
use crate::skills::SkillInfo;
use crate::storage::keyring::{resolve_key, KeySource, MemoryStore, SecretStore};
use crate::shell::tools::Touched;
use crate::shell::ShellInfo;
use crate::storage::repo::Attachment;
use crate::storage::Db;

pub struct AppState {
    /// `~/.sarvam` layout.
    pub home: SarvamPaths,
    pub settings: Arc<SettingsStore>,
    pub plugins: Arc<PluginStore>,
    /// Local MCP servers.
    pub mcp: Arc<McpManager>,
    /// Tool calls waiting for the user's Allow/Deny.
    pub approvals: Arc<Approvals>,
    /// `None` until an API key is available.
    pub client: RwLock<Option<SarvamClient>>,
    pub key_source: RwLock<KeySource>,
    pub secrets: Arc<dyn SecretStore>,
    pub db: Db,
    /// Cached `/v2/models` result.
    pub models: RwLock<Vec<ModelInfo>>,
    /// Active runs by run id.
    pub runs: Mutex<HashMap<String, CancellationToken>>,
    /// Parsed files waiting to be sent, oldest first.
    pub pending_attachments: Mutex<Vec<Attachment>>,
    /// Paths the user dropped on the window. Only these may be read, so the
    /// webview can't ask for arbitrary files.
    pub dropped_paths: Mutex<Vec<(PathBuf, Instant)>>,
    /// Shell, languages and packages on this computer (detected once).
    pub shell_info: tokio::sync::OnceCell<Arc<ShellInfo>>,
    /// Files the computer tools touched; the UI may open or reveal these.
    pub touched: Arc<Touched>,
    /// Code graphs of project folders (`<drive>:\.sarvam\codegraph`).
    pub codegraph: Arc<crate::codegraph::Manager>,
}

/// Parsed files kept for sending; the oldest are dropped beyond this.
const MAX_PENDING_ATTACHMENTS: usize = 40;
/// How long a dropped path stays readable.
const DROP_GRANT: Duration = Duration::from_secs(120);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Build a client for `key` (base URL from `SARVAM_BASE_URL` or the default).
pub fn build_client(key: &str) -> Option<SarvamClient> {
    SarvamClient::builder().api_key(key).build().ok()
}

impl AppState {
    /// State with an explicit client and an in-memory secret store (tests).
    pub fn new(client: Option<SarvamClient>, db: Db) -> Self {
        let source = if client.is_some() { KeySource::Env } else { KeySource::None };
        Self::assemble(client, source, Arc::new(MemoryStore::default()), db)
    }

    /// Resolve the key (keychain, then env) and build the client.
    pub fn from_secrets(db: Db, secrets: Arc<dyn SecretStore>, env_key: Option<String>) -> Self {
        let (key, source) = resolve_key(secrets.as_ref(), env_key);
        let client = key.as_deref().and_then(build_client);
        let source = if client.is_some() { source } else { KeySource::None };
        Self::assemble(client, source, secrets, db)
    }

    fn assemble(client: Option<SarvamClient>, source: KeySource, secrets: Arc<dyn SecretStore>, db: Db) -> Self {
        // Tests get a throwaway home; the app replaces it with `with_home`.
        let home = SarvamPaths::at(std::env::temp_dir().join(format!("sarvam-state-{}", uuid::Uuid::new_v4().simple())));
        AppState {
            settings: Arc::new(SettingsStore::load(&home.settings())),
            plugins: Arc::new(PluginStore::new(home.plugins())),
            mcp: Arc::new(McpManager::new(home.mcp_config())),
            approvals: Arc::new(Approvals::default()),
            client: RwLock::new(client),
            key_source: RwLock::new(source),
            secrets,
            db,
            models: RwLock::new(Vec::new()),
            runs: Mutex::new(HashMap::new()),
            pending_attachments: Mutex::new(Vec::new()),
            dropped_paths: Mutex::new(Vec::new()),
            shell_info: tokio::sync::OnceCell::new(),
            touched: Arc::new(Touched::default()),
            codegraph: Arc::new(crate::codegraph::Manager::with_cli(home.root().join("codegraph"))),
            home,
        }
    }

    /// Detect the shell and languages on first use.
    pub async fn shell_info(&self) -> Arc<ShellInfo> {
        self.shell_info.get_or_init(|| async { Arc::new(crate::shell::detect().await) }).await.clone()
    }

    /// Record paths from a drop on the window.
    pub fn allow_dropped(&self, paths: &[PathBuf]) {
        let now = Instant::now();
        let mut d = lock(&self.dropped_paths);
        d.retain(|(_, at)| now.duration_since(*at) < DROP_GRANT);
        d.extend(paths.iter().map(|p| (p.clone(), now)));
    }

    /// Whether `path` was dropped recently.
    pub fn is_dropped(&self, path: &Path) -> bool {
        let now = Instant::now();
        lock(&self.dropped_paths).iter().any(|(p, at)| p == path && now.duration_since(*at) < DROP_GRANT)
    }

    /// Keep a parsed file until it is sent or discarded.
    pub fn stash_attachment(&self, a: Attachment) {
        let mut p = lock(&self.pending_attachments);
        p.push(a);
        let extra = p.len().saturating_sub(MAX_PENDING_ATTACHMENTS);
        p.drain(..extra);
    }

    /// Take parsed files by id, in the order given. Unknown ids are an error.
    pub fn take_attachments(&self, ids: &[String]) -> Result<Vec<Attachment>, String> {
        let mut p = lock(&self.pending_attachments);
        if ids.iter().any(|id| !p.iter().any(|a| &a.id == id)) {
            return Err("An attached file is no longer available. Remove it and drop it again.".into());
        }
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(i) = p.iter().position(|a| &a.id == id) {
                out.push(p.remove(i));
            }
        }
        Ok(out)
    }

    pub fn discard_attachment(&self, id: &str) {
        lock(&self.pending_attachments).retain(|a| a.id != id);
    }

    pub fn with_mcp(mut self, mcp: Arc<McpManager>) -> Self {
        self.mcp = mcp;
        self
    }

    /// Use `home` for settings, plugins, skills and `mcp.json`.
    pub fn with_home(mut self, home: SarvamPaths) -> Self {
        self.settings = Arc::new(SettingsStore::load(&home.settings()));
        self.plugins = Arc::new(PluginStore::new(home.plugins()));
        self.mcp = Arc::new(McpManager::new(home.mcp_config()));
        // Used only where paths have no drive letter (macOS/Linux).
        self.codegraph = Arc::new(crate::codegraph::Manager::with_cli(home.root().join("codegraph")));
        self.home = home;
        self
    }

    /// User skills plus enabled plugins' skills, with on/off state.
    pub fn skills(&self) -> Vec<SkillInfo> {
        crate::skills::discover(&self.home.skills(), &self.plugins.plugin_skills(), &self.settings.get().disabled_skills)
    }

    /// Hand enabled plugins' MCP servers to the manager for its next reload.
    /// They stay `disabled` until the user turns them on.
    pub fn sync_plugin_servers(&self) {
        let s = self.settings.get();
        let extra = self
            .plugins
            .plugin_servers()
            .into_iter()
            .map(|p| {
                let mut config = p.config;
                config.disabled = !s.enabled_plugin_servers.contains(&p.key);
                config.auto_approve = s.plugin_auto_approve.get(&p.key).cloned().unwrap_or_default();
                ExtraServer { key: p.key, plugin_id: p.plugin_id, config }
            })
            .collect();
        self.mcp.set_extra_servers(extra);
    }

    pub fn client(&self) -> Option<SarvamClient> {
        self.client.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn key_source(&self) -> KeySource {
        *self.key_source.read().unwrap_or_else(|p| p.into_inner())
    }

    pub fn set_client(&self, client: Option<SarvamClient>, source: KeySource) {
        let source = if client.is_some() { source } else { KeySource::None };
        *self.client.write().unwrap_or_else(|p| p.into_inner()) = client;
        *self.key_source.write().unwrap_or_else(|p| p.into_inner()) = source;
        // A new key may see a different catalogue.
        self.models.write().unwrap_or_else(|p| p.into_inner()).clear();
    }

    pub fn cached_models(&self) -> Vec<ModelInfo> {
        self.models.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn set_models(&self, models: Vec<ModelInfo>) {
        *self.models.write().unwrap_or_else(|p| p.into_inner()) = models;
    }

    pub fn model(&self, id: &str) -> Option<ModelInfo> {
        self.models.read().unwrap_or_else(|p| p.into_inner()).iter().find(|m| m.id == id).cloned()
    }

    /// `max_tokens` for a model: its default, else the fallback.
    pub fn max_tokens_for(&self, id: &str) -> u32 {
        self.model(id).map(|m| m.max_tokens_or_default()).unwrap_or(FALLBACK_MAX_TOKENS)
    }

    /// Register a run and return its cancellation token.
    pub fn register_run(&self, run_id: &str) -> CancellationToken {
        let token = CancellationToken::new();
        lock(&self.runs).insert(run_id.to_string(), token.clone());
        token
    }

    pub fn finish_run(&self, run_id: &str) {
        lock(&self.runs).remove(run_id);
    }

    /// Cancel a run. Returns false if no such run is active.
    pub fn cancel_run(&self, run_id: &str) -> bool {
        match lock(&self.runs).get(run_id) {
            Some(t) => {
                t.cancel();
                true
            }
            None => false,
        }
    }

    /// Cancel every active run (used on shutdown).
    pub fn cancel_all(&self) {
        for t in lock(&self.runs).values() {
            t.cancel();
        }
    }

    pub fn active_runs(&self) -> usize {
        lock(&self.runs).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        AppState::new(None, Db::open_in_memory().unwrap())
    }

    #[test]
    fn stop_cancels_registered_token() {
        let s = state();
        let t = s.register_run("r1");
        assert!(!t.is_cancelled());
        assert!(s.cancel_run("r1"));
        assert!(t.is_cancelled());
        assert!(!s.cancel_run("missing"));
        s.finish_run("r1");
        assert_eq!(s.active_runs(), 0);
        assert!(!s.cancel_run("r1"));
    }

    #[test]
    fn max_tokens_falls_back() {
        let s = state();
        assert_eq!(s.max_tokens_for("anything"), FALLBACK_MAX_TOKENS);
    }

    #[test]
    fn from_secrets_prefers_keychain() {
        let db = Db::open_in_memory().unwrap();
        let s = AppState::from_secrets(db.clone(), Arc::new(MemoryStore::with("kc")), Some("env".into()));
        assert_eq!(s.key_source(), KeySource::Keychain);
        assert!(s.client().is_some());
        let s = AppState::from_secrets(db.clone(), Arc::new(MemoryStore::default()), Some("env".into()));
        assert_eq!(s.key_source(), KeySource::Env);
        let s = AppState::from_secrets(db, Arc::new(MemoryStore::default()), None);
        assert_eq!(s.key_source(), KeySource::None);
        assert!(s.client().is_none());
    }
}
