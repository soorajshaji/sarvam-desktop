//! Run one command in a fresh shell process and collect its output.
//!
//! - The command is written to a script file and run with `-File` (PowerShell)
//!   or `bash file`, so quoting and multi-line commands work as written.
//! - Output is UTF-8: PowerShell's output encoding is set, and Python is told
//!   to use UTF-8.
//! - The full output streams to the UI and to a log file. The model gets the
//!   first and last lines; the log path lets it search the rest.
//! - Stop and timeouts kill the whole process tree (a Windows job object, or
//!   a process group elsewhere).
//! - `SARVAM_*` variables (the API key in development) are removed from the
//!   environment.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;

/// Lines kept from the start of the output.
const HEAD_LINES: usize = 100;
/// Lines kept from the end.
const TAIL_LINES: usize = 100;
/// Output up to this size goes to the model whole.
const INLINE_LINES: usize = 250;
const INLINE_CHARS: usize = 20_000;
/// Longest line sent to the model.
const MAX_LINE_CHARS: usize = 1_000;
/// A run without a newline is split after this many bytes.
const MAX_PARTIAL_BYTES: usize = 16 * 1024;
/// Live output sent to the UI per command; the log file has everything.
const UI_CAP_BYTES: usize = 512 * 1024;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellKind {
    /// PowerShell 7 (`pwsh`).
    Pwsh,
    /// Windows PowerShell 5.1 (`powershell.exe`).
    WindowsPowerShell,
    Bash,
    Sh,
}

#[derive(Debug, Clone)]
pub struct Shell {
    pub kind: ShellKind,
    pub program: PathBuf,
}

impl Shell {
    pub fn label(&self) -> &'static str {
        match self.kind {
            ShellKind::Pwsh => "PowerShell 7",
            ShellKind::WindowsPowerShell => "Windows PowerShell 5.1",
            ShellKind::Bash => "bash",
            ShellKind::Sh => "sh",
        }
    }

    pub fn is_powershell(&self) -> bool {
        matches!(self.kind, ShellKind::Pwsh | ShellKind::WindowsPowerShell)
    }

    /// The best shell on this system.
    pub fn detect() -> Shell {
        let find = |name: &str| crate::mcp::config::resolve_command(name).ok().filter(|p| !cfg!(windows) || p.is_file());
        if cfg!(windows) {
            if let Some(p) = find("pwsh") {
                return Shell { kind: ShellKind::Pwsh, program: p };
            }
            let p = find("powershell").unwrap_or_else(|| PathBuf::from("powershell.exe"));
            return Shell { kind: ShellKind::WindowsPowerShell, program: p };
        }
        for dir in ["/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"] {
            let p = Path::new(dir).join("bash");
            if p.is_file() {
                return Shell { kind: ShellKind::Bash, program: p };
            }
        }
        Shell { kind: ShellKind::Sh, program: PathBuf::from("/bin/sh") }
    }

    /// Script text and extension for `command`.
    fn script(&self, command: &str) -> (String, &'static str) {
        if self.is_powershell() {
            let body = format!(
                "$ErrorActionPreference = 'Continue'\n\
                 $ProgressPreference = 'SilentlyContinue'\n\
                 try {{ [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 }} catch {{}}\n\
                 $OutputEncoding = [System.Text.Encoding]::UTF8\n\
                 $PSDefaultParameterValues['*:Encoding'] = 'utf8'\n\
                 $global:LASTEXITCODE = 0\n\
                 {command}\n\
                 $__sarvamOk = $?\n\
                 if ($LASTEXITCODE) {{ exit $LASTEXITCODE }}\n\
                 if (-not $__sarvamOk) {{ exit 1 }}\n"
            );
            (body, "ps1")
        } else {
            (format!("{command}\n"), "sh")
        }
    }

    fn args(&self, script: &Path) -> Vec<String> {
        let s = script.display().to_string();
        if self.is_powershell() {
            vec!["-NoLogo".into(), "-NoProfile".into(), "-NonInteractive".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), s]
        } else {
            vec![s]
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Exited(Option<i32>),
    TimedOut(Duration),
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct RunResult {
    pub ended: Ended,
    pub lines: usize,
    pub bytes: u64,
    /// The text for the model.
    pub summary: String,
    /// Set when the output was too long to send whole.
    pub log: Option<PathBuf>,
}

impl RunResult {
    pub fn success(&self) -> bool {
        self.ended == Ended::Exited(Some(0))
    }
}

/// Live output callback.
pub type OnChunk = Arc<dyn Fn(String) + Send + Sync>;

pub struct RunSpec<'a> {
    pub command: &'a str,
    pub cwd: &'a Path,
    pub timeout: Duration,
    /// Where the script file and the log go.
    pub scratch: &'a Path,
    pub id: &'a str,
    /// Run sandboxed: read anywhere, write only inside `scratch` (Windows).
    pub sandbox: bool,
}

/// Collects output from both pipes: line counts, the first and last lines,
/// and the full log file.
struct Collector {
    log: Option<std::io::BufWriter<std::fs::File>>,
    head: Vec<String>,
    tail: VecDeque<String>,
    lines: usize,
    bytes: u64,
    partial: [Vec<u8>; 2],
    ui_sent: usize,
    ui_capped: bool,
}

fn clip_line(s: &str) -> String {
    if s.chars().count() <= MAX_LINE_CHARS {
        s.to_string()
    } else {
        format!("{}… [line cut]", s.chars().take(MAX_LINE_CHARS).collect::<String>())
    }
}

impl Collector {
    fn new(log: Option<std::fs::File>) -> Self {
        Collector {
            log: log.map(std::io::BufWriter::new),
            head: Vec::new(),
            tail: VecDeque::new(),
            lines: 0,
            bytes: 0,
            partial: [Vec::new(), Vec::new()],
            ui_sent: 0,
            ui_capped: false,
        }
    }

    fn line(&mut self, raw: &[u8]) {
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        let text = clip_line(&String::from_utf8_lossy(raw));
        self.lines += 1;
        if self.head.len() < INLINE_LINES {
            self.head.push(text);
        } else {
            if self.tail.len() == TAIL_LINES {
                self.tail.pop_front();
            }
            self.tail.push_back(text);
        }
    }

    /// Take bytes from one pipe; returns the part to show in the UI.
    fn push(&mut self, stream: usize, data: &[u8]) -> Option<String> {
        self.bytes += data.len() as u64;
        if let Some(f) = self.log.as_mut() {
            let _ = f.write_all(data);
        }
        let mut buf = std::mem::take(&mut self.partial[stream]);
        buf.extend_from_slice(data);
        let mut start = 0;
        while let Some(i) = buf[start..].iter().position(|&b| b == b'\n') {
            let end = start + i;
            self.line(&buf[start..end]);
            start = end + 1;
        }
        let mut rest = buf.split_off(start);
        if rest.len() > MAX_PARTIAL_BYTES {
            self.line(&rest);
            rest.clear();
        }
        self.partial[stream] = rest;

        if self.ui_capped {
            return None;
        }
        let room = UI_CAP_BYTES.saturating_sub(self.ui_sent);
        let take = data.len().min(room);
        self.ui_sent += take;
        let mut chunk = String::from_utf8_lossy(&data[..take]).into_owned();
        if take < data.len() {
            self.ui_capped = true;
            chunk.push_str("\n… live output stops here; the rest is in the full output file.\n");
        }
        (!chunk.is_empty()).then_some(chunk)
    }

    fn finish(&mut self) {
        for s in 0..2 {
            let rest = std::mem::take(&mut self.partial[s]);
            if !rest.is_empty() {
                self.line(&rest);
            }
        }
        if let Some(f) = self.log.as_mut() {
            let _ = f.flush();
        }
    }

    fn inline(&self) -> bool {
        self.lines <= INLINE_LINES && self.head.iter().map(|l| l.chars().count() + 1).sum::<usize>() <= INLINE_CHARS
    }
}

fn clip_block(lines: &[String], max_chars: usize, from_end: bool) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut n = 0;
    let iter: Box<dyn Iterator<Item = &String>> = if from_end { Box::new(lines.iter().rev()) } else { Box::new(lines.iter()) };
    for l in iter {
        n += l.chars().count() + 1;
        if n > max_chars && !out.is_empty() {
            break;
        }
        out.push(l);
    }
    if from_end {
        out.reverse();
    }
    out.join("\n")
}

fn status_line(ended: &Ended) -> String {
    match ended {
        Ended::Exited(Some(c)) => format!("Exit code: {c}"),
        Ended::Exited(None) => "The process ended without an exit code (killed by a signal).".into(),
        Ended::TimedOut(d) => format!("Timed out after {} s; the command was stopped.", d.as_secs()),
        Ended::Cancelled => "Stopped by the user.".into(),
    }
}

fn summarize(c: &Collector, ended: &Ended, log: Option<&Path>) -> String {
    let mut s = status_line(ended);
    if c.lines == 0 {
        s.push_str("\n(no output)");
        return s;
    }
    if c.inline() {
        s.push('\n');
        s.push_str(&c.head.join("\n"));
        return s;
    }
    let head: Vec<String> = c.head.iter().take(HEAD_LINES).cloned().collect();
    let tail: Vec<String> = c.tail.iter().cloned().collect();
    // Lines kept in `head` beyond HEAD_LINES are dropped from the view too.
    let shown_tail = if c.lines <= INLINE_LINES {
        c.head[HEAD_LINES.min(c.head.len())..].iter().rev().take(TAIL_LINES).rev().cloned().collect::<Vec<_>>()
    } else {
        tail
    };
    let omitted = c.lines.saturating_sub(head.len() + shown_tail.len());
    s.push_str(&format!("\nOutput: {} lines, {} bytes.", c.lines, c.bytes));
    if let Some(p) = log {
        s.push_str(&format!(" Full output saved to: {}", p.display()));
    }
    s.push_str(&format!("\n--- first {} lines ---\n", head.len()));
    s.push_str(&clip_block(&head, 10_000, false));
    if omitted > 0 {
        s.push_str(&format!("\n--- {omitted} lines not shown ---"));
    }
    if !shown_tail.is_empty() {
        s.push_str(&format!("\n--- last {} lines ---\n", shown_tail.len()));
        s.push_str(&clip_block(&shown_tail, 8_000, true));
    }
    s
}

/// Environment for commands: the app's own variables removed, UTF-8 for Python.
fn apply_env(cmd: &mut tokio::process::Command) {
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_uppercase().starts_with("SARVAM_") {
            cmd.env_remove(&k);
        }
    }
    cmd.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1").env("NO_COLOR", "1");
    if cfg!(not(windows)) && std::env::var_os("LANG").is_none() {
        cmd.env("LANG", "C.UTF-8");
    }
}

/// The same environment as `apply_env`, as a list (for the sandbox).
#[cfg(windows)]
fn env_list(scratch: &Path) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let mut env: Vec<(std::ffi::OsString, std::ffi::OsString)> =
        std::env::vars_os().filter(|(k, _)| !k.to_string_lossy().to_uppercase().starts_with("SARVAM_")).collect();
    let tmp = scratch.join("tmp");
    let _ = std::fs::create_dir_all(&tmp);
    for (k, v) in [
        ("PYTHONIOENCODING", "utf-8".into()),
        ("PYTHONUTF8", "1".into()),
        ("NO_COLOR", "1".into()),
        ("PYTHONDONTWRITEBYTECODE", "1".into()),
        // The normal temp folder isn't writable from the sandbox.
        ("TEMP", tmp.display().to_string()),
        ("TMP", tmp.display().to_string()),
    ] {
        env.retain(|(x, _)| !x.eq_ignore_ascii_case(k));
        env.push((k.into(), v.into()));
    }
    env
}

/// Run `spec.command`. `on_chunk` receives live output.
pub async fn run(shell: &Shell, spec: RunSpec<'_>, cancel: &CancellationToken, on_chunk: OnChunk) -> Result<RunResult, String> {
    if !spec.cwd.is_dir() {
        return Err(format!("The folder {} does not exist.", spec.cwd.display()));
    }
    if spec.sandbox && !cfg!(windows) {
        return Err("The command sandbox is only available on Windows for now. Turn it off in Settings, Computer.".into());
    }
    let cmd_dir = spec.scratch.join(".commands");
    let out_dir = spec.scratch.join("outputs");
    std::fs::create_dir_all(&cmd_dir).map_err(|e| format!("can't create {}: {e}", cmd_dir.display()))?;
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("can't create {}: {e}", out_dir.display()))?;
    #[cfg(windows)]
    if spec.sandbox {
        let dir = spec.scratch.to_path_buf();
        tokio::task::spawn_blocking(move || super::sandbox::prepare_folder(&dir))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("can't prepare the sandbox folder: {e}"))?;
    }

    let (body, ext) = shell.script(spec.command);
    let script = cmd_dir.join(format!("{}.{ext}", spec.id));
    // A BOM lets Windows PowerShell 5.1 read non-ASCII text (Hindi, accents) correctly.
    let mut bytes = if shell.is_powershell() { vec![0xEF, 0xBB, 0xBF] } else { Vec::new() };
    bytes.extend_from_slice(body.as_bytes());
    std::fs::write(&script, bytes).map_err(|e| format!("can't write the command file: {e}"))?;
    let _cleanup = RemoveOnDrop(script.clone());

    let log_path = out_dir.join(format!("{}.log", spec.id));
    let log = std::fs::File::create(&log_path).ok();
    let collector = Arc::new(Mutex::new(Collector::new(log)));

    #[cfg(windows)]
    if spec.sandbox {
        let ended = run_sandboxed(shell, &script, &spec, cancel, collector.clone(), on_chunk).await?;
        return Ok(finish(&collector, ended, log_path));
    }

    let mut cmd = tokio::process::Command::new(&shell.program);
    cmd.args(shell.args(&script))
        .current_dir(spec.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    apply_env(&mut cmd);
    let mut wrapped = process_wrap::tokio::CommandWrap::from(cmd);
    wrapped.wrap(process_wrap::tokio::KillOnDrop);
    #[cfg(windows)]
    {
        wrapped.wrap(process_wrap::tokio::CreationFlags(CREATE_NO_WINDOW));
        wrapped.wrap(process_wrap::tokio::JobObject);
    }
    #[cfg(unix)]
    wrapped.wrap(process_wrap::tokio::ProcessGroup::leader());
    let mut child = wrapped.spawn().map_err(|e| format!("can't start {}: {e}", shell.program.display()))?;

    let mut readers = Vec::new();
    let pipes: [Option<Box<dyn tokio::io::AsyncRead + Unpin + Send>>; 2] = [
        child.stdout().take().map(|p| Box::new(p) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        child.stderr().take().map(|p| Box::new(p) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
    ];
    for (i, pipe) in pipes.into_iter().enumerate() {
        let Some(mut pipe) = pipe else { continue };
        let (c, cb) = (collector.clone(), on_chunk.clone());
        readers.push(tokio::spawn(async move {
            let mut buf = vec![0u8; 8192];
            loop {
                match pipe.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let chunk = c.lock().unwrap_or_else(|p| p.into_inner()).push(i, &buf[..n]);
                        if let Some(chunk) = chunk {
                            cb(chunk);
                        }
                    }
                }
            }
        }));
    }

    let ended = {
        let wait = child.wait();
        tokio::pin!(wait);
        tokio::select! {
            r = &mut wait => Ended::Exited(r.ok().and_then(|s| s.code())),
            _ = cancel.cancelled() => Ended::Cancelled,
            _ = tokio::time::sleep(spec.timeout) => Ended::TimedOut(spec.timeout),
        }
    };
    if !matches!(ended, Ended::Exited(_)) {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
    }
    // A background process can keep the pipes open; don't wait for it forever.
    for r in readers {
        let abort = r.abort_handle();
        if tokio::time::timeout(Duration::from_secs(2), r).await.is_err() {
            abort.abort();
        }
    }

    Ok(finish(&collector, ended, log_path))
}

/// Close the log and build the result; the log is kept only when the
/// output was too long to send whole.
fn finish(collector: &Mutex<Collector>, ended: Ended, log_path: PathBuf) -> RunResult {
    let mut c = collector.lock().unwrap_or_else(|p| p.into_inner());
    c.finish();
    c.log = None;
    let keep_log = !c.inline();
    if !keep_log {
        let _ = std::fs::remove_file(&log_path);
    }
    let log = keep_log.then_some(log_path);
    let summary = summarize(&c, &ended, log.as_deref());
    RunResult { ended, lines: c.lines, bytes: c.bytes, summary, log }
}

/// Run the script at Low integrity (see `sandbox.rs`).
#[cfg(windows)]
async fn run_sandboxed(
    shell: &Shell,
    script: &Path,
    spec: &RunSpec<'_>,
    cancel: &CancellationToken,
    collector: Arc<Mutex<Collector>>,
    on_chunk: OnChunk,
) -> Result<Ended, String> {
    use std::io::Read;
    let env = env_list(spec.scratch);
    let mut child = super::sandbox::spawn(&shell.program, &shell.args(script), spec.cwd, &env)
        .map_err(|e| format!("can't start the sandboxed command: {e}"))?;
    let mut readers = Vec::new();
    for (i, pipe) in [child.stdout.take(), child.stderr.take()].into_iter().enumerate() {
        let Some(mut pipe) = pipe else { continue };
        let (c, cb) = (collector.clone(), on_chunk.clone());
        readers.push(std::thread::spawn(move || {
            let mut buf = vec![0u8; 8192];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let chunk = c.lock().unwrap_or_else(|p| p.into_inner()).push(i, &buf[..n]);
                if let Some(chunk) = chunk {
                    cb(chunk);
                }
            }
        }));
    }
    let child = Arc::new(child);
    let waiter = child.clone();
    let wait = tokio::task::spawn_blocking(move || waiter.wait());
    tokio::pin!(wait);
    let ended = tokio::select! {
        r = &mut wait => Ended::Exited(r.ok().flatten()),
        _ = cancel.cancelled() => Ended::Cancelled,
        _ = tokio::time::sleep(spec.timeout) => Ended::TimedOut(spec.timeout),
    };
    // Also ends anything the command left running, as the normal path does
    // when its job object is dropped.
    child.kill();
    if !matches!(ended, Ended::Exited(_)) {
        let _ = tokio::time::timeout(Duration::from_secs(5), wait).await;
    }
    // Killing the job closes the pipes, so the readers finish.
    let _ = tokio::task::spawn_blocking(move || {
        for r in readers {
            let _ = r.join();
        }
    })
    .await;
    Ok(ended)
}

struct RemoveOnDrop(PathBuf);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(text: &str) -> Collector {
        let mut c = Collector::new(None);
        c.push(0, text.as_bytes());
        c.finish();
        c
    }

    #[test]
    fn short_output_is_sent_whole() {
        let c = collect("a\r\nb\nc");
        assert_eq!(c.lines, 3);
        assert_eq!(summarize(&c, &Ended::Exited(Some(0)), None), "Exit code: 0\na\nb\nc");
        assert_eq!(summarize(&collect(""), &Ended::Exited(Some(2)), None), "Exit code: 2\n(no output)");
    }

    #[test]
    fn long_output_keeps_first_and_last_lines() {
        let text: String = (1..=100_000).map(|i| format!("{i}\n")).collect();
        let c = collect(&text);
        assert_eq!(c.lines, 100_000);
        let s = summarize(&c, &Ended::Exited(Some(0)), Some(Path::new("/tmp/x.log")));
        assert!(s.contains("Output: 100000 lines"));
        assert!(s.contains("Full output saved to: /tmp/x.log"));
        assert!(s.contains("--- first 100 lines ---\n1\n2\n"));
        assert!(s.contains("--- 99800 lines not shown ---"));
        assert!(s.ends_with("99999\n100000"));
        assert!(s.len() < 3_000, "{}", s.len());
    }

    #[test]
    fn medium_output_with_long_lines_is_cut() {
        let text: String = (0..200).map(|i| format!("{i} {}\n", "x".repeat(300))).collect();
        let c = collect(&text);
        assert!(!c.inline());
        let s = summarize(&c, &Ended::Exited(Some(0)), None);
        assert!(s.contains("--- first 100 lines ---"));
        assert!(s.contains("--- last 100 lines ---"));
        assert!(s.contains("199 xxx"));
    }

    #[test]
    fn ui_stream_is_capped() {
        let mut c = Collector::new(None);
        let big = vec![b'a'; UI_CAP_BYTES + 10];
        let first = c.push(0, &big).unwrap();
        assert!(first.ends_with("full output file.\n"));
        assert_eq!(c.push(0, b"more"), None);
    }

    #[tokio::test]
    async fn runs_a_command_with_utf8_and_exit_codes() {
        let shell = Shell::detect();
        let d = tempfile::tempdir().unwrap();
        let cancel = CancellationToken::new();
        let seen = Arc::new(Mutex::new(String::new()));
        let s2 = seen.clone();
        let cb: OnChunk = Arc::new(move |c| s2.lock().unwrap().push_str(&c));
        let cmd = if shell.is_powershell() { "Write-Output 'नमस्ते'; 1..3 | ForEach-Object { $_ }" } else { "echo 'नमस्ते'; for i in 1 2 3; do echo $i; done" };
        let spec = RunSpec { command: cmd, cwd: d.path(), timeout: Duration::from_secs(60), scratch: d.path(), id: "t1", sandbox: false };
        let r = run(&shell, spec, &cancel, cb).await.unwrap();
        assert!(r.success(), "{r:?}");
        assert_eq!(r.summary, "Exit code: 0\nनमस्ते\n1\n2\n3");
        assert!(seen.lock().unwrap().contains("नमस्ते"));
        assert!(!d.path().join(".commands").join("t1.ps1").exists(), "script file is removed");

        let fail = if shell.is_powershell() { "cmd /c exit 3" } else { "exit 3" };
        let spec = RunSpec { command: fail, cwd: d.path(), timeout: Duration::from_secs(60), scratch: d.path(), id: "t2", sandbox: false };
        let r = run(&shell, spec, &cancel, Arc::new(|_| {})).await.unwrap();
        assert_eq!(r.ended, Ended::Exited(Some(3)));
    }

    #[tokio::test]
    async fn timeout_kills_the_command() {
        let shell = Shell::detect();
        let d = tempfile::tempdir().unwrap();
        let cmd = if shell.is_powershell() { "Start-Sleep -Seconds 30" } else { "sleep 30" };
        let spec = RunSpec { command: cmd, cwd: d.path(), timeout: Duration::from_millis(1500), scratch: d.path(), id: "t3", sandbox: false };
        let started = std::time::Instant::now();
        let r = run(&shell, spec, &CancellationToken::new(), Arc::new(|_| {})).await.unwrap();
        assert!(matches!(r.ended, Ended::TimedOut(_)));
        assert!(started.elapsed() < Duration::from_secs(15));
    }

    /// PowerShell and its UTF-8 setup work inside the sandbox; writes land in
    /// the scratch folder only.
    #[cfg(windows)]
    #[tokio::test]
    async fn sandboxed_powershell_writes_only_to_scratch() {
        let shell = Shell::detect();
        let d = tempfile::tempdir().unwrap();
        let scratch = d.path().join("scratch");
        std::fs::create_dir_all(&scratch).unwrap();
        let outside = d.path().join("outside.txt");
        let cmd = format!(
            "Write-Output 'नमस्ते'\n'ok' | Set-Content inside.txt\ntry {{ 'x' | Set-Content -Path '{}' -ErrorAction Stop; 'WROTE' }} catch {{ 'BLOCKED' }}",
            outside.display()
        );
        let spec = RunSpec { command: &cmd, cwd: &scratch, timeout: Duration::from_secs(120), scratch: &scratch, id: "s1", sandbox: true };
        let r = run(&shell, spec, &CancellationToken::new(), Arc::new(|_| {})).await.unwrap();
        assert!(r.summary.contains("नमस्ते"), "{}", r.summary);
        assert!(r.summary.contains("BLOCKED"), "{}", r.summary);
        assert!(scratch.join("inside.txt").exists());
        assert!(!outside.exists());
    }

    #[test]
    fn app_secrets_are_not_passed_on() {
        std::env::set_var("SARVAM_API_KEY", "secret");
        let mut cmd = tokio::process::Command::new("x");
        apply_env(&mut cmd);
        let removed = cmd.as_std().get_envs().any(|(k, v)| k == "SARVAM_API_KEY" && v.is_none());
        assert!(removed);
    }
}
