//! Claude-compatible plugin marketplaces.
//!
//! A marketplace is a git repo (or local folder) with
//! `.claude-plugin/marketplace.json`. Plugins are fetched with the system
//! `git` into `~/.sarvam/plugins/cache/<marketplace>/<plugin>/`.
//!
//! What a plugin contributes here: its skills (always, while enabled) and its
//! MCP servers (listed, but off until the user turns each one on). Commands,
//! agents and hooks are inventoried and shown, never run.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::mcp::config::ServerConfig;

const GIT_TIMEOUT: Duration = Duration::from_secs(180);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ---------------------------------------------------------------------------
// Names and specs
// ---------------------------------------------------------------------------

/// Letters, digits, `.`, `_`, `-`; starts with a letter or digit; no `..`.
pub fn valid_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 128
        && n.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && !n.contains("..")
}

const RESERVED: &[&str] = &[
    "claude-code-marketplace", "claude-code-plugins", "claude-plugins-official", "anthropic-marketplace",
    "anthropic-plugins", "agent-skills", "anthropic-agent-skills", "claude-community", "claude-plugins-community",
    "inline", "builtin", "skills-dir", "synced",
];

/// Where a marketplace comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MarketSource {
    /// Cloned with git.
    Git { url: String, r#ref: Option<String> },
    /// A folder on disk, read in place.
    Directory { path: String },
}

fn is_shorthand(s: &str) -> bool {
    let mut parts = s.split('/');
    let (Some(a), Some(b), None) = (parts.next(), parts.next(), parts.next()) else { return false };
    [a, b].iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
}

/// Plain `http://` is refused: anyone on the network could swap the plugin's code.
fn git_url_ok(u: &str) -> bool {
    !u.starts_with('-')
        && !u.contains(char::is_whitespace)
        && (u.starts_with("https://") || u.starts_with("ssh://") || u.starts_with("file://")
            || (u.starts_with("git@") && u.contains(':')))
}

/// `owner/repo[@ref|#ref]`, a git URL (`#ref` allowed), or a local folder.
pub fn parse_market_spec(spec: &str) -> Result<MarketSource, String> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Err("enter owner/repo, a git URL or a folder path".into());
    }
    let p = Path::new(spec);
    if p.is_absolute() && p.is_dir() {
        return Ok(MarketSource::Directory { path: spec.to_string() });
    }
    let (base, r#ref) = match spec.rsplit_once('#').or_else(|| if git_url_ok(spec) { None } else { spec.rsplit_once('@') }) {
        Some((b, r)) if !r.is_empty() => (b, Some(r.to_string())),
        _ => (spec, None),
    };
    if let Some(r) = &r#ref {
        if r.starts_with('-') || !r.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/')) {
            return Err(format!("invalid ref '{r}'"));
        }
    }
    if is_shorthand(base) {
        return Ok(MarketSource::Git { url: format!("https://github.com/{base}.git"), r#ref });
    }
    if git_url_ok(base) {
        return Ok(MarketSource::Git { url: base.to_string(), r#ref });
    }
    Err(format!("'{spec}' is not owner/repo, a git URL or an existing folder"))
}

// ---------------------------------------------------------------------------
// marketplace.json
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct MarketplaceFile {
    pub name: String,
    pub description: Option<String>,
    pub owner: Option<Value>,
    pub metadata: Option<Value>,
    pub plugins: Vec<Value>,
}

/// Resolved plugin source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginSource {
    /// Path relative to the marketplace root.
    Relative(String),
    Git { url: String, r#ref: Option<String>, sha: Option<String>, subdir: Option<String> },
    Unsupported(String),
}

fn safe_relative(p: &str) -> Option<String> {
    let p = p.trim().replace('\\', "/");
    let path = Path::new(&p);
    if path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir | Component::Prefix(_) | Component::RootDir)) {
        return None;
    }
    Some(p)
}

pub fn parse_source(v: &Value, plugin_root: Option<&str>) -> PluginSource {
    let opt = |o: &Value, k: &str| o.get(k).and_then(Value::as_str).map(str::to_string).filter(|s| !s.is_empty());
    match v {
        Value::String(s) => {
            let s = if !s.starts_with("./") && s != "." && !s.contains('/') {
                match plugin_root {
                    Some(root) => format!("{}/{s}", root.trim_end_matches('/')),
                    None => format!("./{s}"),
                }
            } else {
                s.clone()
            };
            match safe_relative(&s) {
                Some(p) => PluginSource::Relative(p),
                None => PluginSource::Unsupported(format!("unsafe path '{s}'")),
            }
        }
        Value::Object(_) => {
            let kind = opt(v, "source").unwrap_or_default();
            let (r#ref, sha) = (opt(v, "ref"), opt(v, "sha"));
            let to_url = |u: String| if is_shorthand(&u) { format!("https://github.com/{u}.git") } else { u };
            match kind.as_str() {
                "github" => match opt(v, "repo").filter(|r| is_shorthand(r)) {
                    Some(repo) => PluginSource::Git { url: format!("https://github.com/{repo}.git"), r#ref, sha, subdir: None },
                    None => PluginSource::Unsupported("github source needs repo owner/repo".into()),
                },
                "url" => match opt(v, "url").filter(|u| git_url_ok(u)) {
                    Some(url) => PluginSource::Git { url, r#ref, sha, subdir: None },
                    None => PluginSource::Unsupported("url source needs a git URL".into()),
                },
                "git-subdir" => match (opt(v, "url").map(to_url).filter(|u| git_url_ok(u)), opt(v, "path").and_then(|p| safe_relative(&p))) {
                    (Some(url), Some(path)) => PluginSource::Git { url, r#ref, sha, subdir: Some(path) },
                    _ => PluginSource::Unsupported("git-subdir source needs url and a safe path".into()),
                },
                other => PluginSource::Unsupported(format!("'{other}' sources are not supported yet")),
            }
        }
        _ => PluginSource::Unsupported("missing source".into()),
    }
}

// ---------------------------------------------------------------------------
// Persistent state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownMarketplace {
    pub source: MarketSource,
    /// Folder holding `.claude-plugin/marketplace.json`.
    pub install_location: String,
    pub last_updated: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPlugin {
    pub name: String,
    pub marketplace: String,
    pub version: Option<String>,
    pub description: Option<String>,
    pub install_path: String,
    pub enabled: bool,
    pub installed_at: i64,
    /// Plugin entry from marketplace.json (manifest fallback).
    #[serde(default)]
    pub entry: Value,
}

impl InstalledPlugin {
    pub fn id(&self) -> String {
        format!("{}@{}", self.name, self.marketplace)
    }
}

fn now_ms() -> i64 {
    crate::storage::repo::now_ms()
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(p: &Path) -> T {
    std::fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

fn write_json<T: Serialize>(p: &Path, v: &T) -> Result<(), String> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(v).map_err(|e| e.to_string())? + "\n").map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, p).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Views for the UI
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginListing {
    pub name: String,
    pub description: Option<String>,
    pub version: Option<String>,
    pub author: Option<String>,
    pub category: Option<String>,
    pub source_kind: String,
    pub unsupported: Option<String>,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceView {
    pub name: String,
    pub source: String,
    pub description: Option<String>,
    pub owner: Option<String>,
    pub last_updated: i64,
    pub plugins: Vec<PluginListing>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Components {
    pub skills: Vec<String>,
    pub commands: Vec<String>,
    pub agents: Vec<String>,
    pub hooks: bool,
    pub mcp_servers: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledView {
    pub id: String,
    pub name: String,
    pub marketplace: String,
    pub version: Option<String>,
    pub description: Option<String>,
    pub enabled: bool,
    pub install_path: String,
    pub installed_at: i64,
    pub components: Components,
}

pub use sarvam_agent_kit::skills::PluginSkills;

/// An MCP server a plugin declares.
#[derive(Debug, Clone)]
pub struct PluginServer {
    pub key: String,
    pub plugin_id: String,
    pub config: ServerConfig,
}

// ---------------------------------------------------------------------------
// Manifest reading
// ---------------------------------------------------------------------------

fn manifest(root: &Path) -> Option<Value> {
    let t = std::fs::read_to_string(root.join(".claude-plugin").join("plugin.json")).ok()?;
    serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()
}

fn str_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        _ => Vec::new(),
    }
}

fn md_names(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension().is_some_and(|x| x == "md")).then(|| p.file_stem().unwrap_or_default().to_string_lossy().to_string())
        })
        .collect();
    v.sort();
    v
}

/// The plugin's skill locations: `skills/`, manifest/entry `skills` paths,
/// or the root itself when it has a `SKILL.md`.
///
/// An explicit list replaces the default `skills/` scan. Marketplaces like
/// `anthropics/skills` point several plugins at one repo root (`"source":
/// "./"`) and list each plugin's own skills; scanning `skills/` too would
/// give every plugin every skill in the repo.
pub fn skill_locations(root: &Path, entry: &Value) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let m = manifest(root);
    let mut declared = str_list(m.as_ref().and_then(|m| m.get("skills")));
    declared.extend(str_list(entry.get("skills")));
    let mut containers = if declared.is_empty() { vec![root.join("skills")] } else { Vec::new() };
    let mut singles = Vec::new();
    for d in declared {
        if let Some(rel) = safe_relative(&d) {
            let p = root.join(rel);
            if p.join("SKILL.md").is_file() {
                singles.push(p);
            } else {
                containers.push(p);
            }
        }
    }
    if root.join("SKILL.md").is_file() && !singles.contains(&root.to_path_buf()) {
        singles.push(root.to_path_buf());
    }
    containers.dedup();
    (containers, singles)
}

fn substitute(s: &str, root: &Path) -> String {
    let r = root.display().to_string();
    s.replace("${CLAUDE_PLUGIN_ROOT}", &r).replace("${SARVAM_PLUGIN_ROOT}", &r)
}

/// MCP servers from `.mcp.json`, the manifest's `mcpServers` (object or
/// path), or the entry when there is no manifest.
pub fn mcp_servers(root: &Path, entry: &Value) -> Vec<(String, ServerConfig)> {
    let m = manifest(root);
    let mut maps: Vec<Value> = Vec::new();
    let load = |p: &Path| -> Option<Value> {
        serde_json::from_str::<Value>(std::fs::read_to_string(p).ok()?.trim_start_matches('\u{feff}')).ok()
    };
    if let Some(v) = load(&root.join(".mcp.json")) {
        maps.push(v);
    }
    let decl = match &m {
        Some(m) => m.get("mcpServers").cloned(),
        None => entry.get("mcpServers").cloned(),
    };
    match decl {
        Some(Value::String(p)) => {
            if let Some(v) = safe_relative(&p).and_then(|rel| load(&root.join(rel))) {
                maps.push(v);
            }
        }
        Some(v @ Value::Object(_)) => maps.push(v),
        _ => {}
    }
    let mut out: BTreeMap<String, ServerConfig> = BTreeMap::new();
    for v in maps {
        let servers = v.get("mcpServers").cloned().unwrap_or(v);
        let Some(obj) = servers.as_object() else { continue };
        for (name, cfg) in obj {
            let Ok(mut sc) = serde_json::from_value::<ServerConfig>(cfg.clone()) else { continue };
            sc.command = sc.command.map(|c| substitute(&c, root));
            sc.args = sc.args.iter().map(|a| substitute(a, root)).collect();
            sc.env = sc.env.iter().map(|(k, v)| (k.clone(), substitute(v, root))).collect();
            out.entry(name.clone()).or_insert(sc);
        }
    }
    out.into_iter().collect()
}

pub fn components(root: &Path, entry: &Value) -> Components {
    let (containers, singles) = skill_locations(root, entry);
    let mut skills: Vec<String> = Vec::new();
    for c in &containers {
        if let Ok(rd) = std::fs::read_dir(c) {
            for e in rd.flatten() {
                if e.path().join("SKILL.md").is_file() {
                    skills.push(e.file_name().to_string_lossy().to_string());
                }
            }
        }
    }
    skills.extend(singles.iter().map(|s| s.file_name().unwrap_or_default().to_string_lossy().to_string()));
    skills.sort();
    skills.dedup();
    let m = manifest(root);
    Components {
        skills,
        commands: md_names(&root.join("commands")),
        agents: md_names(&root.join("agents")),
        hooks: root.join("hooks").join("hooks.json").is_file()
            || m.as_ref().is_some_and(|m| m.get("hooks").is_some())
            || entry.get("hooks").is_some(),
        mcp_servers: mcp_servers(root, entry).into_iter().map(|(n, _)| n).collect(),
    }
}

// ---------------------------------------------------------------------------
// Filesystem and git helpers
// ---------------------------------------------------------------------------

/// Copy a directory tree, skipping `.git` and symlinks.
fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let ft = e.file_type()?;
        let name = e.file_name();
        if name == ".git" || ft.is_symlink() {
            continue;
        }
        let to = dst.join(&name);
        if ft.is_dir() {
            copy_dir(&e.path(), &to)?;
        } else if ft.is_file() {
            std::fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

fn remove_dir(p: &Path) {
    if p.exists() {
        let _ = std::fs::remove_dir_all(p);
    }
}

/// Run git with prompts disabled and no console window.
async fn git(args: &[&str], cwd: Option<&Path>) -> Result<String, String> {
    let mut cmd = tokio::process::Command::new("git");
    cmd.args(["-c", "core.longpaths=true", "-c", "advice.detachedHead=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = tokio::time::timeout(GIT_TIMEOUT, cmd.output())
        .await
        .map_err(|_| format!("git timed out after {}s", GIT_TIMEOUT.as_secs()))?
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "git is not installed or not on PATH".to_string()
            } else {
                format!("could not run git: {e}")
            }
        })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let err = err.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("git failed").trim().to_string();
        Err(err)
    }
}

/// Shallow clone `url` (at `ref`, or checking out `sha`) into `dest`.
async fn clone(url: &str, r#ref: Option<&str>, sha: Option<&str>, dest: &Path) -> Result<(), String> {
    remove_dir(dest);
    let dest_s = dest.to_string_lossy().to_string();
    let mut args = vec!["clone", "--depth", "1", "--no-recurse-submodules"];
    if let Some(r) = r#ref {
        args.extend(["--branch", r]);
    }
    args.extend(["--", url, &dest_s]);
    if let Err(e) = git(&args, None).await {
        remove_dir(dest);
        return Err(e);
    }
    if let Some(sha) = sha {
        let fetched = git(&["fetch", "--depth", "1", "origin", sha], Some(dest)).await;
        let checked = match fetched {
            Ok(_) => git(&["checkout", "--detach", sha], Some(dest)).await,
            Err(e) => Err(e),
        };
        if let Err(e) = checked {
            remove_dir(dest);
            return Err(format!("could not check out {sha}: {e}"));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Store
// ---------------------------------------------------------------------------

pub struct PluginStore {
    root: PathBuf,
    lock: tokio::sync::Mutex<()>,
}

fn source_label(s: &MarketSource) -> String {
    match s {
        MarketSource::Git { url, r#ref } => {
            let short = url
                .strip_prefix("https://github.com/")
                .map(|r| r.trim_end_matches(".git").to_string())
                .unwrap_or_else(|| url.clone());
            match r#ref {
                Some(r) => format!("{short}#{r}"),
                None => short,
            }
        }
        MarketSource::Directory { path } => path.clone(),
    }
}

fn read_market_file(dir: &Path) -> Result<MarketplaceFile, String> {
    let p = dir.join(".claude-plugin").join("marketplace.json");
    let t = std::fs::read_to_string(&p).map_err(|_| "no .claude-plugin/marketplace.json in this repository".to_string())?;
    serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| format!("invalid marketplace.json: {e}"))
}

fn entry_str(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string).filter(|s| !s.is_empty())
}

fn author_name(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Object(o) => o.get("name").and_then(Value::as_str).map(str::to_string),
        _ => None,
    }
}

impl PluginStore {
    pub fn new(root: PathBuf) -> Self {
        PluginStore { root, lock: tokio::sync::Mutex::new(()) }
    }

    fn known_path(&self) -> PathBuf {
        self.root.join("known_marketplaces.json")
    }
    fn installed_path(&self) -> PathBuf {
        self.root.join("installed_plugins.json")
    }
    fn known(&self) -> BTreeMap<String, KnownMarketplace> {
        read_json(&self.known_path())
    }
    fn installed(&self) -> BTreeMap<String, InstalledPlugin> {
        read_json(&self.installed_path())
    }

    // ---- read side -------------------------------------------------------

    pub fn marketplaces(&self) -> Vec<MarketplaceView> {
        let installed = self.installed();
        self.known()
            .into_iter()
            .map(|(name, k)| {
                let file = read_market_file(Path::new(&k.install_location));
                let root = Path::new(&k.install_location);
                let (plugins, description, owner, error) = match file {
                    Ok(f) => {
                        let plugin_root = f.metadata.as_ref().and_then(|m| m.get("pluginRoot")).and_then(Value::as_str).map(str::to_string);
                        let plugins = f
                            .plugins
                            .iter()
                            .filter_map(|e| {
                                let pname = entry_str(e, "name").filter(|n| valid_name(n))?;
                                let src = parse_source(e.get("source").unwrap_or(&Value::Null), plugin_root.as_deref());
                                // Relative plugins can show their own manifest before install.
                                let local = match &src {
                                    PluginSource::Relative(p) => manifest(&root.join(p)),
                                    _ => None,
                                };
                                let pick = |k: &str| entry_str(e, k).or_else(|| local.as_ref().and_then(|m| entry_str(m, k)));
                                Some(PluginListing {
                                    installed: installed.contains_key(&format!("{pname}@{name}")),
                                    description: pick("description"),
                                    version: local.as_ref().and_then(|m| entry_str(m, "version")).or_else(|| entry_str(e, "version")),
                                    author: author_name(e.get("author")).or_else(|| author_name(local.as_ref().and_then(|m| m.get("author")))),
                                    category: entry_str(e, "category"),
                                    source_kind: match &src {
                                        PluginSource::Relative(_) => "local".into(),
                                        PluginSource::Git { subdir: Some(_), .. } => "git-subdir".into(),
                                        PluginSource::Git { .. } => "git".into(),
                                        PluginSource::Unsupported(_) => "unsupported".into(),
                                    },
                                    unsupported: match src {
                                        PluginSource::Unsupported(why) => Some(why),
                                        _ => None,
                                    },
                                    name: pname,
                                })
                            })
                            .collect();
                        (plugins, f.description.or_else(|| f.metadata.as_ref().and_then(|m| entry_str(m, "description"))), author_name(f.owner.as_ref()), None)
                    }
                    Err(e) => (Vec::new(), None, None, Some(e)),
                };
                MarketplaceView { source: source_label(&k.source), last_updated: k.last_updated, name, description, owner, plugins, error }
            })
            .collect()
    }

    pub fn installed_views(&self) -> Vec<InstalledView> {
        self.installed()
            .into_values()
            .map(|p| InstalledView {
                id: p.id(),
                components: components(Path::new(&p.install_path), &p.entry),
                name: p.name,
                marketplace: p.marketplace,
                version: p.version,
                description: p.description,
                enabled: p.enabled,
                install_path: p.install_path,
                installed_at: p.installed_at,
            })
            .collect()
    }

    pub fn plugin_skills(&self) -> Vec<PluginSkills> {
        self.installed()
            .into_values()
            .filter(|p| p.enabled)
            .map(|p| {
                let (containers, singles) = skill_locations(Path::new(&p.install_path), &p.entry);
                PluginSkills { id: p.id(), short: p.name.clone(), containers, singles }
            })
            .collect()
    }

    /// MCP servers of enabled plugins, keyed `<plugin>:<server>`.
    pub fn plugin_servers(&self) -> Vec<PluginServer> {
        let mut out: Vec<PluginServer> = Vec::new();
        for p in self.installed().into_values().filter(|p| p.enabled) {
            for (name, config) in mcp_servers(Path::new(&p.install_path), &p.entry) {
                let mut key = format!("{}:{name}", p.name);
                if out.iter().any(|s| s.key == key) {
                    key = format!("{}:{name}@{}", p.name, p.marketplace);
                }
                out.push(PluginServer { key, plugin_id: p.id(), config });
            }
        }
        out
    }

    // ---- marketplaces ----------------------------------------------------

    pub async fn add_marketplace(&self, spec: &str) -> Result<String, String> {
        let source = parse_market_spec(spec)?;
        let _g = self.lock.lock().await;
        let mut known = self.known();
        let staging = self.root.join("marketplaces").join(format!(".adding-{}", uuid::Uuid::new_v4().simple()));
        let location = match &source {
            MarketSource::Git { url, r#ref } => {
                clone(url, r#ref.as_deref(), None, &staging).await?;
                staging.clone()
            }
            MarketSource::Directory { path } => PathBuf::from(path),
        };
        let file = match read_market_file(&location) {
            Ok(f) => f,
            Err(e) => {
                remove_dir(&staging);
                return Err(e);
            }
        };
        let name = file.name.clone();
        let fail = |msg: String| {
            remove_dir(&staging);
            Err(msg)
        };
        if !valid_name(&name) {
            return fail(format!("marketplace name '{name}' is not valid"));
        }
        if RESERVED.contains(&name.as_str()) && !matches!(&source, MarketSource::Git { url, .. } if url.starts_with("https://github.com/anthropics/")) {
            return fail(format!("the name '{name}' is reserved for official Anthropic marketplaces"));
        }
        if known.contains_key(&name) {
            return fail(format!("a marketplace named '{name}' is already added"));
        }
        let install_location = match &source {
            MarketSource::Git { .. } => {
                let final_dir = self.root.join("marketplaces").join(&name);
                remove_dir(&final_dir);
                std::fs::rename(&staging, &final_dir).map_err(|e| e.to_string())?;
                final_dir
            }
            MarketSource::Directory { .. } => location,
        };
        known.insert(
            name.clone(),
            KnownMarketplace { source, install_location: install_location.display().to_string(), last_updated: now_ms() },
        );
        write_json(&self.known_path(), &known)?;
        Ok(name)
    }

    pub async fn update_marketplace(&self, name: &str) -> Result<(), String> {
        let _g = self.lock.lock().await;
        let mut known = self.known();
        let k = known.get_mut(name).ok_or_else(|| format!("no marketplace '{name}'"))?;
        if let MarketSource::Git { url, r#ref } = &k.source {
            let dir = PathBuf::from(&k.install_location);
            let staging = dir.with_file_name(format!(".updating-{name}"));
            clone(url, r#ref.as_deref(), None, &staging).await?;
            read_market_file(&staging).inspect_err(|_| remove_dir(&staging))?;
            remove_dir(&dir);
            std::fs::rename(&staging, &dir).map_err(|e| e.to_string())?;
        }
        k.last_updated = now_ms();
        write_json(&self.known_path(), &known)
    }

    /// Remove a marketplace and uninstall its plugins.
    pub async fn remove_marketplace(&self, name: &str) -> Result<(), String> {
        let _g = self.lock.lock().await;
        let mut known = self.known();
        let k = known.remove(name).ok_or_else(|| format!("no marketplace '{name}'"))?;
        if matches!(k.source, MarketSource::Git { .. }) {
            remove_dir(Path::new(&k.install_location));
        }
        let mut installed = self.installed();
        installed.retain(|_, p| p.marketplace != name);
        remove_dir(&self.root.join("cache").join(name));
        write_json(&self.installed_path(), &installed)?;
        write_json(&self.known_path(), &known)
    }

    // ---- plugins ---------------------------------------------------------

    pub async fn install(&self, plugin: &str, marketplace: &str) -> Result<String, String> {
        if !valid_name(plugin) || !valid_name(marketplace) {
            return Err("invalid plugin or marketplace name".into());
        }
        let _g = self.lock.lock().await;
        let known = self.known();
        let k = known.get(marketplace).ok_or_else(|| format!("no marketplace '{marketplace}'"))?;
        let market_root = PathBuf::from(&k.install_location);
        let file = read_market_file(&market_root)?;
        let entry = file
            .plugins
            .iter()
            .find(|e| e.get("name").and_then(Value::as_str) == Some(plugin))
            .cloned()
            .ok_or_else(|| format!("plugin '{plugin}' is not in marketplace '{marketplace}'"))?;
        let plugin_root = file.metadata.as_ref().and_then(|m| m.get("pluginRoot")).and_then(Value::as_str);
        let dest = self.root.join("cache").join(marketplace).join(plugin);
        let staging = dest.with_file_name(format!(".installing-{plugin}"));
        remove_dir(&staging);

        match parse_source(entry.get("source").unwrap_or(&Value::Null), plugin_root) {
            PluginSource::Relative(rel) => {
                let src = market_root.join(&rel);
                let canon_root = market_root.canonicalize().map_err(|e| e.to_string())?;
                let canon = src.canonicalize().map_err(|_| format!("source path does not exist: {rel}"))?;
                if !canon.starts_with(&canon_root) || !canon.is_dir() {
                    return Err(format!("source path is outside the marketplace: {rel}"));
                }
                copy_dir(&canon, &staging).map_err(|e| e.to_string())?;
            }
            PluginSource::Git { url, r#ref, sha, subdir } => {
                let tmp = dest.with_file_name(format!(".clone-{plugin}"));
                clone(&url, r#ref.as_deref(), sha.as_deref(), &tmp).await?;
                let from = match &subdir {
                    Some(s) => tmp.join(s),
                    None => tmp.clone(),
                };
                let result = if from.is_dir() {
                    copy_dir(&from, &staging).map_err(|e| e.to_string())
                } else {
                    Err(format!("path '{}' not found in the repository", subdir.unwrap_or_default()))
                };
                remove_dir(&tmp);
                result?;
            }
            PluginSource::Unsupported(why) => return Err(why),
        }

        remove_dir(&dest);
        std::fs::rename(&staging, &dest).map_err(|e| e.to_string())?;
        let m = manifest(&dest);
        let mut installed = self.installed();
        let id = format!("{plugin}@{marketplace}");
        let enabled = installed.get(&id).map(|p| p.enabled).unwrap_or(true);
        installed.insert(
            id.clone(),
            InstalledPlugin {
                name: plugin.to_string(),
                marketplace: marketplace.to_string(),
                version: m.as_ref().and_then(|m| entry_str(m, "version")).or_else(|| entry_str(&entry, "version")),
                description: entry_str(&entry, "description").or_else(|| m.as_ref().and_then(|m| entry_str(m, "description"))),
                install_path: dest.display().to_string(),
                enabled,
                installed_at: now_ms(),
                entry,
            },
        );
        write_json(&self.installed_path(), &installed)?;
        Ok(id)
    }

    pub async fn uninstall(&self, id: &str) -> Result<(), String> {
        let _g = self.lock.lock().await;
        let mut installed = self.installed();
        let p = installed.remove(id).ok_or_else(|| format!("plugin '{id}' is not installed"))?;
        let cache = self.root.join("cache");
        let path = PathBuf::from(&p.install_path);
        if path.starts_with(&cache) {
            remove_dir(&path);
        }
        write_json(&self.installed_path(), &installed)
    }

    pub async fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        let _g = self.lock.lock().await;
        let mut installed = self.installed();
        installed.get_mut(id).ok_or_else(|| format!("plugin '{id}' is not installed"))?.enabled = enabled;
        write_json(&self.installed_path(), &installed)
    }

    /// Re-fetch a plugin from its marketplace (refreshing the marketplace first).
    pub async fn update_plugin(&self, id: &str) -> Result<(), String> {
        let (name, market) = id.split_once('@').ok_or("invalid plugin id")?;
        let (name, market) = (name.to_string(), market.to_string());
        self.update_marketplace(&market).await?;
        self.install(&name, &market).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(p: &Path, t: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t).unwrap();
    }

    #[test]
    fn spec_parsing() {
        assert_eq!(
            parse_market_spec("anthropics/claude-plugins-official").unwrap(),
            MarketSource::Git { url: "https://github.com/anthropics/claude-plugins-official.git".into(), r#ref: None }
        );
        assert_eq!(
            parse_market_spec("acme/tools@v2").unwrap(),
            MarketSource::Git { url: "https://github.com/acme/tools.git".into(), r#ref: Some("v2".into()) }
        );
        assert_eq!(
            parse_market_spec("https://gitlab.com/a/b.git#main").unwrap(),
            MarketSource::Git { url: "https://gitlab.com/a/b.git".into(), r#ref: Some("main".into()) }
        );
        assert!(matches!(parse_market_spec("git@github.com:a/b.git").unwrap(), MarketSource::Git { r#ref: None, .. }));
        assert!(matches!(
            parse_source(&json!({"source": "url", "url": "http://example.com/a.git"}), None),
            PluginSource::Unsupported(_)
        ));
        for bad in ["", "--upload-pack=evil", "a/b/c", "ext::sh -c x", "acme/tools#--evil", "http://example.com/a.git"] {
            assert!(parse_market_spec(bad).is_err(), "{bad}");
        }
        assert!(valid_name("my-plugin.v2") && !valid_name("../x") && !valid_name("-x") && !valid_name("a..b"));
    }

    #[test]
    fn source_parsing() {
        assert_eq!(parse_source(&json!("./plugins/x"), None), PluginSource::Relative("./plugins/x".into()));
        assert_eq!(parse_source(&json!("x"), Some("./plugins")), PluginSource::Relative("./plugins/x".into()));
        assert!(matches!(parse_source(&json!("../evil"), None), PluginSource::Unsupported(_)));
        assert_eq!(
            parse_source(&json!({"source": "github", "repo": "a/b", "ref": "v1"}), None),
            PluginSource::Git { url: "https://github.com/a/b.git".into(), r#ref: Some("v1".into()), sha: None, subdir: None }
        );
        assert_eq!(
            parse_source(&json!({"source": "git-subdir", "url": "a/mono", "path": "tools/x"}), None),
            PluginSource::Git { url: "https://github.com/a/mono.git".into(), r#ref: None, sha: None, subdir: Some("tools/x".into()) }
        );
        assert!(matches!(parse_source(&json!({"source": "git-subdir", "url": "a/b", "path": "../x"}), None), PluginSource::Unsupported(_)));
        assert!(matches!(parse_source(&json!({"source": "npm", "package": "x"}), None), PluginSource::Unsupported(_)));
    }

    /// A local marketplace folder with one relative plugin (skill + MCP
    /// server + command) and one plugin from a local git repo.
    fn fixture(dir: &Path) -> PathBuf {
        let m = dir.join("market");
        write(
            &m.join(".claude-plugin/marketplace.json"),
            &json!({
                "name": "test-market", "owner": {"name": "Tester"}, "description": "Test plugins",
                "plugins": [
                    {"name": "docs", "source": "./plugins/docs", "description": "Docs tools", "category": "productivity"},
                    {"name": "remote", "source": {"source": "url", "url": format!("file:///{}", dir.join("remote-repo").display().to_string().replace('\\', "/"))}},
                    {"name": "npmthing", "source": {"source": "npm", "package": "x"}}
                ]
            })
            .to_string(),
        );
        let p = m.join("plugins/docs");
        write(&p.join(".claude-plugin/plugin.json"), r#"{"name": "docs", "version": "1.2.0"}"#);
        write(&p.join("skills/summarize/SKILL.md"), "---\nname: summarize\ndescription: Summarize docs\n---\nBe short.");
        write(&p.join("commands/brief.md"), "# brief");
        write(
            &p.join(".mcp.json"),
            r#"{"mcpServers": {"helper": {"command": "${CLAUDE_PLUGIN_ROOT}/bin/helper", "args": ["--root", "${CLAUDE_PLUGIN_ROOT}"]}}}"#,
        );
        m
    }

    /// Same shape as anthropics/skills: plugins share the repo root and list
    /// their own skills.
    #[tokio::test]
    async fn root_source_with_listed_skills_gets_only_those() {
        let dir = tempfile::tempdir().unwrap();
        let m = dir.path().join("mono");
        write(
            &m.join(".claude-plugin/marketplace.json"),
            &json!({"name": "mono", "owner": {"name": "x"}, "plugins": [
                {"name": "docs", "source": "./", "strict": false, "skills": ["./skills/pdf", "./skills/docx"]},
                {"name": "art", "source": "./", "strict": false, "skills": ["./skills/art"]}
            ]})
            .to_string(),
        );
        for s in ["pdf", "docx", "art", "other"] {
            write(&m.join(format!("skills/{s}/SKILL.md")), &format!("---\nname: {s}\ndescription: {s} skill\n---\nbody"));
        }
        let store = PluginStore::new(dir.path().join("plugins"));
        store.add_marketplace(&m.display().to_string()).await.unwrap();
        store.install("docs", "mono").await.unwrap();
        store.install("art", "mono").await.unwrap();
        let mut by: Vec<_> = store.installed_views().into_iter().map(|p| (p.name, p.components.skills)).collect();
        by.sort();
        assert_eq!(by, vec![("art".to_string(), vec!["art".to_string()]), ("docs".into(), vec!["docx".into(), "pdf".into()])]);
        let ids: Vec<_> = crate::skills::discover(&dir.path().join("none"), &store.plugin_skills(), &[]).into_iter().map(|s| s.id).collect();
        // Listed order is kept; the unlisted `other` skill is never picked up.
        assert_eq!(ids, vec!["art:art", "docs:pdf", "docs:docx"]);
    }

    fn git_ok() -> bool {
        std::process::Command::new("git").arg("--version").output().is_ok_and(|o| o.status.success())
    }

    #[tokio::test]
    async fn local_marketplace_install_flow() {
        let dir = tempfile::tempdir().unwrap();
        let market = fixture(dir.path());
        let store = PluginStore::new(dir.path().join("plugins"));

        let name = store.add_marketplace(&market.display().to_string()).await.unwrap();
        assert_eq!(name, "test-market");
        assert!(store.add_marketplace(&market.display().to_string()).await.unwrap_err().contains("already added"));

        let views = store.marketplaces();
        assert_eq!(views.len(), 1);
        let ps: Vec<_> = views[0].plugins.iter().map(|p| (p.name.as_str(), p.source_kind.as_str(), p.installed)).collect();
        assert_eq!(ps, vec![("docs", "local", false), ("remote", "git", false), ("npmthing", "unsupported", false)]);
        assert_eq!(views[0].plugins[0].version.as_deref(), Some("1.2.0"));
        assert_eq!(views[0].owner.as_deref(), Some("Tester"));

        let id = store.install("docs", "test-market").await.unwrap();
        assert_eq!(id, "docs@test-market");
        let inst = store.installed_views();
        assert_eq!(inst[0].components.skills, vec!["summarize"]);
        assert_eq!(inst[0].components.commands, vec!["brief"]);
        assert_eq!(inst[0].components.mcp_servers, vec!["helper"]);
        assert!(store.marketplaces()[0].plugins[0].installed);

        let servers = store.plugin_servers();
        assert_eq!(servers[0].key, "docs:helper");
        let root = &inst[0].install_path;
        assert_eq!(servers[0].config.command.as_deref(), Some(format!("{root}/bin/helper").as_str()));
        assert_eq!(servers[0].config.args[1], *root);

        let skills = store.plugin_skills();
        assert_eq!(skills[0].short, "docs");
        let found = crate::skills::discover(&dir.path().join("none"), &skills, &[]);
        assert_eq!(found[0].id, "docs:summarize");

        assert!(store.install("npmthing", "test-market").await.unwrap_err().contains("not supported"));
        assert!(store.install("nope", "test-market").await.is_err());

        store.set_enabled(&id, false).await.unwrap();
        assert!(store.plugin_servers().is_empty() && store.plugin_skills().is_empty());
        store.set_enabled(&id, true).await.unwrap();

        store.uninstall(&id).await.unwrap();
        assert!(store.installed_views().is_empty());
        assert!(!Path::new(root).exists());

        store.install("docs", "test-market").await.unwrap();
        store.remove_marketplace("test-market").await.unwrap();
        assert!(store.marketplaces().is_empty() && store.installed_views().is_empty());
        assert!(market.exists(), "a local marketplace folder is never deleted");
    }

    #[tokio::test]
    async fn git_marketplace_and_git_plugin_source() {
        if !git_ok() {
            eprintln!("git not available; skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        // Plugin repo used by the `url` source.
        let repo = dir.path().join("remote-repo");
        write(&repo.join("skills/hello/SKILL.md"), "---\nname: hello\ndescription: Say hello\n---\nHi");
        let run = |args: &[&str], cwd: &Path| {
            let ok = std::process::Command::new("git")
                .args(["-c", "user.email=t@t", "-c", "user.name=t", "-c", "init.defaultBranch=main"])
                .args(args)
                .current_dir(cwd)
                .output()
                .unwrap();
            assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
        };
        run(&["init", "-q"], &repo);
        run(&["add", "."], &repo);
        run(&["commit", "-qm", "init"], &repo);
        // Marketplace itself as a git repo.
        let market = fixture(dir.path());
        run(&["init", "-q"], &market);
        run(&["add", "."], &market);
        run(&["commit", "-qm", "init"], &market);

        let store = PluginStore::new(dir.path().join("plugins"));
        let url = format!("file:///{}", market.display().to_string().replace('\\', "/"));
        assert_eq!(store.add_marketplace(&url).await.unwrap(), "test-market");
        assert!(dir.path().join("plugins/marketplaces/test-market/.claude-plugin/marketplace.json").is_file());

        store.install("remote", "test-market").await.unwrap();
        let inst = store.installed_views();
        assert_eq!(inst[0].components.skills, vec!["hello"]);
        assert!(!Path::new(&inst[0].install_path).join(".git").exists());

        store.update_plugin("remote@test-market").await.unwrap();
        store.remove_marketplace("test-market").await.unwrap();
        assert!(!dir.path().join("plugins/marketplaces/test-market").exists());

        let missing = format!("file:///{}", dir.path().join("nope").display().to_string().replace('\\', "/"));
        assert!(store.add_marketplace(&missing).await.is_err());
    }
}
