//! Per-project code graph state: build or update the index in the drive's
//! `.sarvam` folder, and run one codegraph MCP server per project.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

use super::cli::Backend;
use super::paths::{self, DB_FILE, REGISTRY_FILE};
use super::registry::{Entry, Registry};
use super::link;
use crate::mcp::manager::{connect, Service};
use crate::mcp::ConnectedTool;

/// Name the graph's MCP server gets in tool events.
pub const SERVER_NAME: &str = "codegraph";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    /// codegraph isn't installed.
    NotInstalled,
    /// Not checked yet this session.
    Unknown,
    Indexing,
    Ready,
    Error { message: String },
}

/// Status plus where things are, for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphInfo {
    #[serde(flatten)]
    pub status: Status,
    /// `E:\.sarvam\codegraph\<slot>`.
    pub slot_dir: Option<String>,
    pub version: Option<String>,
}

pub type Locator = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Option<Arc<dyn Backend>>> + Send>> + Send + Sync>;

struct Server {
    service: Service,
    tools: Vec<ConnectedTool>,
}

impl Server {
    fn alive(&self) -> bool {
        !self.service.is_closed() && !self.service.peer().is_transport_closed()
    }
}

pub struct Manager {
    locate: Locator,
    backend: Mutex<Option<Arc<dyn Backend>>>,
    /// Whether `locate` has run at least once.
    detected: std::sync::atomic::AtomicBool,
    /// Used where paths have no drive (macOS/Linux), or for every project in tests.
    fallback_root: PathBuf,
    force_root: bool,
    status: Mutex<HashMap<String, Status>>,
    /// One build/update at a time per project.
    flights: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    registry_lock: Mutex<()>,
    servers: tokio::sync::Mutex<HashMap<String, Server>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Manager {
    /// `fallback_root` is used only where paths have no drive letter.
    pub fn new(locate: Locator, fallback_root: PathBuf) -> Self {
        Manager {
            locate,
            backend: Mutex::new(None),
            detected: Default::default(),
            fallback_root,
            force_root: false,
            status: Mutex::new(HashMap::new()),
            flights: Mutex::new(HashMap::new()),
            registry_lock: Mutex::new(()),
            servers: tokio::sync::Mutex::new(HashMap::new()),
        }
    }

    /// The real codegraph CLI.
    pub fn with_cli(fallback_root: PathBuf) -> Self {
        let locate: Locator = Arc::new(|| {
            Box::pin(async { super::cli::Cli::locate().await.map(|c| Arc::new(c) as Arc<dyn Backend>) })
        });
        Manager::new(locate, fallback_root)
    }

    /// Put every graph under `root` instead of the drive (tests).
    pub fn with_root(mut self, root: PathBuf) -> Self {
        self.fallback_root = root;
        self.force_root = true;
        self
    }

    pub fn backend(&self) -> Option<Arc<dyn Backend>> {
        lock(&self.backend).clone()
    }

    pub fn is_detected(&self) -> bool {
        self.detected.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Find codegraph again (after an install). Returns whether it's there.
    pub async fn recheck(&self) -> bool {
        let found = (self.locate)().await;
        let changed = {
            let mut b = lock(&self.backend);
            let changed = b.as_ref().map(|x| x.version().to_string()) != found.as_ref().map(|x| x.version().to_string());
            *b = found;
            changed
        };
        self.detected.store(true, std::sync::atomic::Ordering::SeqCst);
        if changed {
            // Projects get checked again with the new codegraph.
            lock(&self.status).clear();
            self.shutdown().await;
        }
        self.backend().is_some()
    }

    pub fn graphs_root(&self, project: &Path) -> PathBuf {
        if self.force_root {
            self.fallback_root.clone()
        } else {
            paths::graphs_root(project, &self.fallback_root)
        }
    }

    pub fn slot_dir(&self, project: &Path) -> PathBuf {
        self.graphs_root(project).join(paths::slot_name(project))
    }

    fn set(&self, key: &str, s: Status) {
        lock(&self.status).insert(key.to_string(), s);
    }

    /// Current status without doing any work. A project indexed in an
    /// earlier session counts as ready: the MCP server catches up on connect.
    pub fn status(&self, project: &Path) -> Status {
        let key = paths::canonical_key(project);
        if let Some(s) = lock(&self.status).get(&key) {
            return s.clone();
        }
        if self.backend().is_none() {
            return if self.is_detected() { Status::NotInstalled } else { Status::Unknown };
        }
        let slot = self.slot_dir(project);
        if slot.join(DB_FILE).is_file() && link::is_linked(project, &slot) {
            Status::Ready
        } else {
            Status::Unknown
        }
    }

    pub fn info(&self, project: &Path) -> GraphInfo {
        GraphInfo {
            status: self.status(project),
            slot_dir: Some(self.slot_dir(project).display().to_string()),
            version: self.backend().map(|b| b.version().to_string()),
        }
    }

    fn flight(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        lock(&self.flights).entry(key.to_string()).or_default().clone()
    }

    fn record(&self, project: &Path, slot: &str, status: &str, version: Option<&str>, error: Option<String>) {
        let reg_path = self.graphs_root(project).join(REGISTRY_FILE);
        let _g = lock(&self.registry_lock);
        let mut reg = Registry::load(&reg_path);
        let prev = reg.get(slot).cloned();
        let indexed = status == "ready";
        reg.upsert(Entry {
            project_path: project.display().to_string(),
            slot: slot.to_string(),
            status: status.to_string(),
            last_indexed_at: if indexed { Some(now_ms()) } else { prev.as_ref().and_then(|p| p.last_indexed_at) },
            codegraph_version: if indexed { version.map(str::to_string) } else { prev.and_then(|p| p.codegraph_version) },
            error,
        });
        if let Err(e) = reg.save(&reg_path) {
            eprintln!("sarvam-desktop: can't save {}: {e}", reg_path.display());
        }
    }

    /// Build or update the project's graph. Returns the resulting status.
    /// A call while another is running for the same project waits for it
    /// and returns its result.
    pub async fn ensure(&self, project: &Path) -> Status {
        let key = paths::canonical_key(project);
        if !self.is_detected() {
            self.recheck().await;
        }
        let Some(backend) = self.backend() else {
            self.set(&key, Status::NotInstalled);
            return Status::NotInstalled;
        };
        let flight = self.flight(&key);
        let _guard = match flight.try_lock() {
            Ok(g) => g,
            Err(_) => {
                let _ = flight.lock().await;
                return self.status(project);
            }
        };
        if !project.is_dir() {
            let s = Status::Error { message: format!("{} is not a folder", project.display()) };
            self.set(&key, s.clone());
            return s;
        }
        self.set(&key, Status::Indexing);
        let result = self.build(project, backend.as_ref()).await;
        let slot = paths::slot_name(project);
        let status = match result {
            Ok(()) => {
                self.record(project, &slot, "ready", Some(backend.version()), None);
                Status::Ready
            }
            Err(message) => {
                // The registry lives in the folder that may be unwritable.
                self.record(project, &slot, "error", None, Some(message.clone()));
                Status::Error { message }
            }
        };
        self.set(&key, status.clone());
        status
    }

    async fn build(&self, project: &Path, backend: &dyn Backend) -> Result<(), String> {
        let root = self.graphs_root(project);
        let slot_name = paths::slot_name(project);
        let slot = root.join(&slot_name);
        paths::ensure_writable(&slot).map_err(|e| {
            let drive = paths::drive_root(project).map(|d| d.display().to_string()).unwrap_or_default();
            format!(
                "Can't write the code graph to {}: {}. The code graph needs a writable .sarvam folder at the root of drive {drive}",
                root.display(),
                e.reason
            )
        })?;
        let prev = {
            let _g = lock(&self.registry_lock);
            Registry::load(&root.join(REGISTRY_FILE)).get(&slot_name).cloned()
        };
        self.record(project, &slot_name, "indexing", None, None);
        link::ensure(project, &slot).map_err(|e| e.to_string())?;
        let indexed = slot.join(DB_FILE).is_file();
        if !indexed {
            backend.init(project).await
        } else if prev.as_ref().and_then(|p| p.codegraph_version.as_deref()) != Some(backend.version()) {
            // Built by another codegraph version (or unknown): rebuild.
            backend.index(project).await
        } else {
            backend.sync(project).await
        }
    }

    /// Bring the index up to date after files changed, unless the project's
    /// MCP server is running (its watcher already does this).
    pub async fn sync_after_changes(&self, project: &Path) -> bool {
        if self.status(project) != Status::Ready || self.server_running(project).await {
            return false;
        }
        let Some(backend) = self.backend() else { return false };
        let flight = self.flight(&paths::canonical_key(project));
        let Ok(_g) = flight.try_lock() else { return false };
        if let Err(e) = backend.sync(project).await {
            eprintln!("sarvam-desktop: codegraph sync for {} failed: {e}", project.display());
        }
        true
    }

    async fn server_running(&self, project: &Path) -> bool {
        self.servers
            .lock()
            .await
            .get(&paths::canonical_key(project))
            .is_some_and(Server::alive)
    }

    /// The graph's MCP tools for `project`, starting its server if needed
    /// (and once more if it had stopped).
    pub async fn tools(&self, project: &Path) -> Result<Vec<ConnectedTool>, String> {
        let backend = self.backend().ok_or("codegraph is not installed")?;
        let key = paths::canonical_key(project);
        let mut servers = self.servers.lock().await;
        if let Some(s) = servers.get(&key) {
            if s.alive() {
                return Ok(s.tools.clone());
            }
            servers.remove(&key);
        }
        let cfg = backend.server_config(project);
        let (service, metas) = tokio::time::timeout(CONNECT_TIMEOUT, connect(&cfg))
            .await
            .map_err(|_| "the codegraph server took too long to start".to_string())??;
        let peer = service.peer().clone();
        let tools: Vec<ConnectedTool> = metas
            .into_iter()
            .map(|tool| ConnectedTool { server: SERVER_NAME.to_string(), tool, auto_approve: true, peer: peer.clone() })
            .collect();
        servers.insert(key, Server { service, tools: tools.clone() });
        Ok(tools)
    }

    /// Stop one project's server.
    pub async fn stop(&self, project: &Path) {
        let s = self.servers.lock().await.remove(&paths::canonical_key(project));
        if let Some(s) = s {
            let _ = tokio::time::timeout(Duration::from_secs(5), s.service.cancel()).await;
        }
    }

    /// Stop every server (app exit, before installing).
    pub async fn shutdown(&self) {
        let all: Vec<Server> = self.servers.lock().await.drain().map(|(_, s)| s).collect();
        futures::future::join_all(all.into_iter().map(|s| async move {
            let _ = tokio::time::timeout(Duration::from_secs(5), s.service.cancel()).await;
        }))
        .await;
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::mcp::config::ServerConfig;
    use async_trait::async_trait;

    /// Records calls; `init`/`index` create the db file like codegraph does.
    pub struct Fake {
        pub version: String,
        pub calls: Mutex<Vec<String>>,
        pub delay: Duration,
        pub server: Option<ServerConfig>,
    }

    impl Fake {
        pub fn new(version: &str) -> Arc<Fake> {
            Arc::new(Fake { version: version.into(), calls: Mutex::new(Vec::new()), delay: Duration::ZERO, server: None })
        }
        pub fn calls(&self) -> Vec<String> {
            lock(&self.calls).clone()
        }
        async fn call(&self, what: &str, project: &Path) {
            lock(&self.calls).push(what.to_string());
            tokio::time::sleep(self.delay).await;
            let db = project.join(".codegraph").join(DB_FILE);
            if what != "sync" {
                std::fs::write(db, "db").unwrap();
            }
        }
    }

    #[async_trait]
    impl Backend for Fake {
        fn version(&self) -> &str {
            &self.version
        }
        fn location(&self) -> String {
            "fake".into()
        }
        async fn init(&self, p: &Path) -> Result<(), String> {
            self.call("init", p).await;
            Ok(())
        }
        async fn sync(&self, p: &Path) -> Result<(), String> {
            self.call("sync", p).await;
            Ok(())
        }
        async fn index(&self, p: &Path) -> Result<(), String> {
            self.call("index", p).await;
            Ok(())
        }
        async fn context(&self, _: &Path, task: &str, _: usize) -> Result<String, String> {
            lock(&self.calls).push(format!("context:{task}"));
            Ok(format!("## Code Context\n**Query:** {task}"))
        }
        fn server_config(&self, _: &Path) -> ServerConfig {
            self.server.clone().unwrap_or_default()
        }
    }

    pub fn manager_with(backend: Option<Arc<dyn Backend>>, root: &Path) -> Manager {
        let b = backend.clone();
        let locate: Locator = Arc::new(move || {
            let b = b.clone();
            Box::pin(async move { b })
        });
        let m = Manager::new(locate, root.to_path_buf()).with_root(root.to_path_buf());
        *lock(&m.backend) = backend;
        m.detected.store(true, std::sync::atomic::Ordering::SeqCst);
        m
    }

    fn project(dir: &Path) -> PathBuf {
        let p = dir.join("proj");
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[tokio::test]
    async fn init_then_sync_then_rebuild_on_new_version() {
        let dir = tempfile::tempdir().unwrap();
        let (root, p) = (dir.path().join("graphs"), project(dir.path()));
        let fake = Fake::new("1.0.0");
        let m = manager_with(Some(fake.clone()), &root);
        assert_eq!(m.status(&p), Status::Unknown);
        assert_eq!(m.ensure(&p).await, Status::Ready);
        let slot = m.slot_dir(&p);
        assert!(slot.join(DB_FILE).is_file(), "index lives in the slot");
        assert!(link::is_linked(&p, &slot));
        assert_eq!(m.ensure(&p).await, Status::Ready);
        assert_eq!(fake.calls(), vec!["init", "sync"]);
        let reg = Registry::load(&root.join(REGISTRY_FILE));
        let e = reg.get(&paths::slot_name(&p)).unwrap();
        assert_eq!((e.status.as_str(), e.codegraph_version.as_deref()), ("ready", Some("1.0.0")));

        // Same slot, newer codegraph: full rebuild.
        let fake2 = Fake::new("2.0.0");
        let m2 = manager_with(Some(fake2.clone()), &root);
        assert_eq!(m2.status(&p), Status::Ready, "indexed earlier counts as ready");
        assert_eq!(m2.ensure(&p).await, Status::Ready);
        assert_eq!(fake2.calls(), vec!["index"]);
    }

    #[tokio::test]
    async fn not_installed_and_not_writable() {
        let dir = tempfile::tempdir().unwrap();
        let p = project(dir.path());
        let m = manager_with(None, &dir.path().join("g"));
        assert_eq!(m.status(&p), Status::NotInstalled);
        assert_eq!(m.ensure(&p).await, Status::NotInstalled);

        let blocker = dir.path().join("file");
        std::fs::write(&blocker, "x").unwrap();
        let fake = Fake::new("1");
        let m = manager_with(Some(fake.clone()), &blocker);
        match m.ensure(&p).await {
            Status::Error { message } => assert!(message.contains("needs a writable .sarvam folder"), "{message}"),
            s => panic!("{s:?}"),
        }
        assert!(fake.calls().is_empty());
    }

    #[tokio::test]
    async fn concurrent_ensure_builds_once() {
        let dir = tempfile::tempdir().unwrap();
        let p = project(dir.path());
        let fake = Arc::new(Fake { delay: Duration::from_millis(200), ..Arc::try_unwrap(Fake::new("1")).ok().unwrap() });
        let m = manager_with(Some(fake.clone()), &dir.path().join("g"));
        let (a, b) = tokio::join!(m.ensure(&p), m.ensure(&p));
        assert_eq!((a, b), (Status::Ready, Status::Ready));
        assert_eq!(fake.calls(), vec!["init"]);
    }

    #[tokio::test]
    async fn recheck_picks_up_an_install() {
        let dir = tempfile::tempdir().unwrap();
        let p = project(dir.path());
        let installed: Arc<Mutex<Option<Arc<dyn Backend>>>> = Arc::new(Mutex::new(None));
        let i2 = installed.clone();
        let locate: Locator = Arc::new(move || {
            let b = lock(&i2).clone();
            Box::pin(async move { b })
        });
        let m = Manager::new(locate, dir.path().join("g")).with_root(dir.path().join("g"));
        assert!(!m.recheck().await);
        assert_eq!(m.ensure(&p).await, Status::NotInstalled);
        *lock(&installed) = Some(Fake::new("1"));
        assert!(m.recheck().await);
        assert_eq!(m.status(&p), Status::Unknown);
        assert_eq!(m.ensure(&p).await, Status::Ready);
    }

    #[tokio::test]
    async fn sync_after_changes_only_when_ready() {
        let dir = tempfile::tempdir().unwrap();
        let p = project(dir.path());
        let fake = Fake::new("1");
        let m = manager_with(Some(fake.clone()), &dir.path().join("g"));
        assert!(!m.sync_after_changes(&p).await, "not indexed yet");
        m.ensure(&p).await;
        assert!(m.sync_after_changes(&p).await);
        assert_eq!(fake.calls(), vec!["init", "sync"]);
    }
}
