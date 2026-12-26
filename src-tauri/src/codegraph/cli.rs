//! Finding the installed codegraph and running it without console windows.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::AsyncReadExt;

use crate::mcp::config::ServerConfig;

pub const SYNC_TIMEOUT: Duration = Duration::from_secs(60);
pub const CONTEXT_TIMEOUT: Duration = Duration::from_secs(8);
const VERSION_TIMEOUT: Duration = Duration::from_secs(20);
/// Full builds can take minutes on big repositories.
const INDEX_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const MAX_OUTPUT: usize = 4 * 1024 * 1024;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// What the manager needs from codegraph. The real one runs the CLI; tests
/// use a fake.
#[async_trait]
pub trait Backend: Send + Sync {
    fn version(&self) -> &str;
    /// Where it was found, for the UI.
    fn location(&self) -> String;
    async fn init(&self, project: &Path) -> Result<(), String>;
    async fn sync(&self, project: &Path) -> Result<(), String>;
    /// Full rebuild.
    async fn index(&self, project: &Path) -> Result<(), String>;
    /// Relevant code for `task`, as markdown, at most `max_chars`.
    async fn context(&self, project: &Path, task: &str, max_chars: usize) -> Result<String, String>;
    /// How to start the MCP server for `project`.
    fn server_config(&self, project: &Path) -> ServerConfig;
}

/// How to start codegraph: a program and the arguments before the command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launcher {
    pub program: PathBuf,
    pub prefix: Vec<OsString>,
    /// The launcher is a `.cmd` script: arguments must stay free of cmd metacharacters.
    pub via_cmd: bool,
}

/// `%LOCALAPPDATA%\codegraph` (official installer and Sarvam's install).
pub fn install_root(local_app_data: &Path) -> PathBuf {
    local_app_data.join("codegraph")
}

pub fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Read `bin\codegraph.cmd` (`@"%~dp0..\node.exe" <flags> "%~dp0..\lib\...\codegraph.js" %*`)
/// so node runs directly: no cmd.exe in between, and killing it stops everything.
pub fn parse_cmd_shim(text: &str, bin_dir: &Path) -> Option<Launcher> {
    let line = text.lines().map(str::trim).find(|l| l.contains("node") && l.contains("%*"))?;
    let line = line.trim_start_matches('@');
    let mut tokens = Vec::new();
    let (mut cur, mut quoted) = (String::new(), false);
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    let dp0 = format!("{}\\", bin_dir.display());
    let mut it = tokens.into_iter().filter(|t| t != "%*").map(|t| t.replace("%~dp0", &dp0));
    let program = PathBuf::from(it.next()?);
    let prefix: Vec<OsString> = it.map(OsString::from).collect();
    if prefix.iter().any(|a| a.to_string_lossy().contains('%')) {
        return None;
    }
    let entry = prefix.iter().rev().find(|a| a.to_string_lossy().ends_with(".js")).map(PathBuf::from)?;
    (program.is_file() && entry.is_file()).then_some(Launcher { program, prefix, via_cmd: false })
}

/// Find codegraph: Sarvam's / the official install first, then PATH.
pub fn find_launcher(local_app_data: Option<&Path>, path_var: &OsStr) -> Option<Launcher> {
    if let Some(lad) = local_app_data {
        let current = install_root(lad).join("current");
        let bin = current.join("bin");
        if let Some(l) = std::fs::read_to_string(bin.join("codegraph.cmd")).ok().and_then(|t| parse_cmd_shim(&t, &bin)) {
            return Some(l);
        }
        let (node, entry) = (current.join("node.exe"), current.join("lib").join("dist").join("bin").join("codegraph.js"));
        if node.is_file() && entry.is_file() {
            return Some(Launcher { program: node, prefix: vec![entry.into()], via_cmd: false });
        }
    }
    let found = if cfg!(windows) {
        crate::mcp::config::resolve_windows("codegraph", path_var, ".EXE;.CMD", |p| p.is_file())
    } else {
        std::env::split_paths(path_var).map(|d| d.join("codegraph")).find(|p| p.is_file())
    }?;
    let via_cmd = found.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    Some(Launcher { program: found, prefix: Vec::new(), via_cmd })
}

/// Output of one codegraph command.
#[derive(Debug, Clone, Default)]
pub struct Output {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    /// The error to show: the end of stderr, else of stdout.
    fn error(&self, what: &str) -> String {
        let text = if self.stderr.trim().is_empty() { &self.stdout } else { &self.stderr };
        let tail: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "|").collect();
        let tail = tail[tail.len().saturating_sub(6)..].join("\n");
        if tail.is_empty() {
            format!("codegraph {what} failed")
        } else {
            format!("codegraph {what} failed: {tail}")
        }
    }
}

/// Cut `s` to `max` characters on a line boundary when possible.
pub fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    let cut = match cut.rfind('\n') {
        Some(i) if i > max / 2 => cut[..i].to_string(),
        _ => cut,
    };
    format!("{cut}\n… (cut to {max} characters)")
}

/// The user's request as one safe argument: one line, no control characters,
/// and (for `.cmd` launchers) nothing cmd.exe would interpret.
pub fn task_arg(task: &str, via_cmd: bool) -> String {
    let one_line: String = task
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control() && !(via_cmd && "\"%^&|<>!".contains(*c)))
        .take(1_000)
        .collect();
    one_line.trim().to_string()
}

pub struct Cli {
    pub launcher: Launcher,
    pub version: String,
}

impl Launcher {
    /// Run codegraph with `args` in `cwd`. `None` timeout means no limit.
    pub async fn run(&self, cwd: Option<&Path>, args: &[OsString], timeout: Duration) -> Result<Output, String> {
        let mut cmd = tokio::process::Command::new(&self.program);
        cmd.args(&self.prefix)
            .args(args)
            .env("CODEGRAPH_TELEMETRY", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(d) = cwd {
            cmd.current_dir(d);
        }
        let mut wrapped = process_wrap::tokio::CommandWrap::from(cmd);
        wrapped.wrap(process_wrap::tokio::KillOnDrop);
        #[cfg(windows)]
        {
            wrapped.wrap(process_wrap::tokio::CreationFlags(CREATE_NO_WINDOW));
            wrapped.wrap(process_wrap::tokio::JobObject);
        }
        #[cfg(unix)]
        wrapped.wrap(process_wrap::tokio::ProcessGroup::leader());
        let mut child = wrapped.spawn().map_err(|e| format!("can't start codegraph ({}): {e}", self.program.display()))?;
        let read = |pipe: Option<Box<dyn tokio::io::AsyncRead + Unpin + Send>>| {
            tokio::spawn(async move {
                let mut buf = Vec::new();
                if let Some(p) = pipe {
                    let _ = p.take(MAX_OUTPUT as u64).read_to_end(&mut buf).await;
                }
                String::from_utf8_lossy(&buf).into_owned()
            })
        };
        let out = read(child.stdout().take().map(|p| Box::new(p) as Box<dyn tokio::io::AsyncRead + Unpin + Send>));
        let err = read(child.stderr().take().map(|p| Box::new(p) as Box<dyn tokio::io::AsyncRead + Unpin + Send>));
        let status = match tokio::time::timeout(timeout, child.wait()).await {
            Ok(r) => r.map_err(|e| format!("codegraph did not finish: {e}"))?,
            Err(_) => {
                let _ = child.start_kill();
                let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
                return Err(format!("codegraph timed out after {}s", timeout.as_secs()));
            }
        };
        let grab = |h: tokio::task::JoinHandle<String>| async move {
            tokio::time::timeout(Duration::from_secs(2), h).await.ok().and_then(Result::ok).unwrap_or_default()
        };
        Ok(Output { success: status.success(), stdout: grab(out).await, stderr: grab(err).await })
    }
}

impl Cli {
    /// Find codegraph and read its version. `None` if it isn't installed
    /// (or doesn't run).
    pub async fn locate() -> Option<Cli> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let launcher = find_launcher(local_app_data().as_deref(), &path)?;
        Cli::with_launcher(launcher).await
    }

    pub async fn with_launcher(launcher: Launcher) -> Option<Cli> {
        let out = launcher.run(None, &["version".into()], VERSION_TIMEOUT).await.ok()?;
        let version = out.stdout.lines().map(str::trim).find(|l| !l.is_empty())?.trim_start_matches('v').to_string();
        (out.success && version.chars().next().is_some_and(|c| c.is_ascii_digit())).then_some(Cli { launcher, version })
    }

    async fn project_cmd(&self, what: &str, project: &Path, extra: &[&str], timeout: Duration) -> Result<Output, String> {
        let mut args: Vec<OsString> = vec![what.into()];
        args.extend(extra.iter().map(OsString::from));
        args.push(project.as_os_str().to_owned());
        let out = self.launcher.run(Some(project), &args, timeout).await?;
        if out.success {
            Ok(out)
        } else {
            Err(out.error(what))
        }
    }
}

#[async_trait]
impl Backend for Cli {
    fn version(&self) -> &str {
        &self.version
    }
    fn location(&self) -> String {
        self.launcher.prefix.last().map(PathBuf::from).unwrap_or_else(|| self.launcher.program.clone()).display().to_string()
    }
    async fn init(&self, project: &Path) -> Result<(), String> {
        self.project_cmd("init", project, &["--yes", "--local-only"], INDEX_TIMEOUT).await.map(|_| ())
    }
    async fn sync(&self, project: &Path) -> Result<(), String> {
        self.project_cmd("sync", project, &["--quiet"], SYNC_TIMEOUT).await.map(|_| ())
    }
    async fn index(&self, project: &Path) -> Result<(), String> {
        self.project_cmd("index", project, &["--quiet"], INDEX_TIMEOUT).await.map(|_| ())
    }
    async fn context(&self, project: &Path, task: &str, max_chars: usize) -> Result<String, String> {
        let task = task_arg(task, self.launcher.via_cmd);
        if task.is_empty() {
            return Ok(String::new());
        }
        let args: Vec<OsString> =
            vec!["context".into(), "--format".into(), "markdown".into(), "--path".into(), project.as_os_str().to_owned(), task.into()];
        let out = self.launcher.run(Some(project), &args, CONTEXT_TIMEOUT).await?;
        if !out.success {
            return Err(out.error("context"));
        }
        Ok(clip(out.stdout.trim(), max_chars))
    }
    fn server_config(&self, project: &Path) -> ServerConfig {
        let mut args: Vec<String> = self.launcher.prefix.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        args.extend(["serve", "--mcp", "--no-telemetry", "--path"].map(String::from));
        args.push(project.display().to_string());
        ServerConfig {
            command: Some(self.launcher.program.display().to_string()),
            args,
            env: [("CODEGRAPH_TELEMETRY".to_string(), "0".to_string())].into(),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_install(lad: &Path, shim: Option<&str>) -> PathBuf {
        let cur = install_root(lad).join("current");
        std::fs::create_dir_all(cur.join("bin")).unwrap();
        std::fs::create_dir_all(cur.join("lib/dist/bin")).unwrap();
        std::fs::write(cur.join("node.exe"), "").unwrap();
        std::fs::write(cur.join("lib/dist/bin/codegraph.js"), "").unwrap();
        if let Some(s) = shim {
            std::fs::write(cur.join("bin/codegraph.cmd"), s).unwrap();
        }
        cur
    }

    #[test]
    fn reads_the_official_shim() {
        let dir = tempfile::tempdir().unwrap();
        let cur = fake_install(
            dir.path(),
            Some("@\"%~dp0..\\node.exe\" --liftoff-only --max-semi-space-size=16 \"%~dp0..\\lib\\dist\\bin\\codegraph.js\" %*\r\n"),
        );
        let l = find_launcher(Some(dir.path()), OsStr::new("")).unwrap();
        assert!(!l.via_cmd);
        assert_eq!(l.prefix.len(), 3);
        assert_eq!(l.prefix[0], "--liftoff-only");
        assert!(l.program.to_string_lossy().ends_with(r"node.exe"), "{l:?}");
        assert!(PathBuf::from(&l.prefix[2]).starts_with(&cur), "{l:?}");
    }

    #[test]
    fn falls_back_to_node_and_entry_then_path() {
        let dir = tempfile::tempdir().unwrap();
        let cur = fake_install(dir.path(), Some("garbage"));
        let l = find_launcher(Some(dir.path()), OsStr::new("")).unwrap();
        assert_eq!(l.program, cur.join("node.exe"));
        assert_eq!(l.prefix, vec![OsString::from(cur.join("lib").join("dist").join("bin").join("codegraph.js"))]);

        let empty = tempfile::tempdir().unwrap();
        assert_eq!(find_launcher(Some(empty.path()), OsStr::new("")), None);
        let bin = empty.path().join("npm");
        std::fs::create_dir_all(&bin).unwrap();
        let name = if cfg!(windows) { "codegraph.cmd" } else { "codegraph" };
        std::fs::write(bin.join(name), "").unwrap();
        let path = std::env::join_paths([&bin]).unwrap();
        let l = find_launcher(Some(empty.path()), &path).unwrap();
        assert_eq!(l.program, bin.join(name));
        assert_eq!(l.via_cmd, cfg!(windows));
    }

    #[test]
    fn task_and_clip() {
        assert_eq!(task_arg("  fix\nthe \"login\" & bug %PATH%  ", true), "fix the login  bug PATH");
        assert_eq!(task_arg("fix \"x\"\tnow", false), "fix \"x\" now");
        assert_eq!(clip("short", 10), "short");
        let long = "line one\nline two\nline three";
        let c = clip(long, 20);
        assert!(c.starts_with("line one\nline two\n…"), "{c}");
        assert_eq!(clip("ééééé", 3), "ééé\n… (cut to 3 characters)");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn timeout_kills_the_process() {
        let l = Launcher { program: "ping".into(), prefix: vec!["-n".into(), "30".into()], via_cmd: false };
        let started = std::time::Instant::now();
        let e = l.run(None, &["127.0.0.1".into()], Duration::from_millis(300)).await.unwrap_err();
        assert!(e.contains("timed out"), "{e}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
