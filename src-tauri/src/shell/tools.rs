//! `run_command`, `write_file`, `read_file` and `edit_file`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use sarvam_sdk::{Tool, ToolError, ToolRegistry};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::exec::{self, OnChunk, RunSpec};
use super::{policy, ShellInfo, Workspace};
use crate::events::{AppEvent, UiEvent};
use crate::mcp::approval::{request_approval, ApprovalRequest, APPROVAL_TIMEOUT};
use crate::mcp::Approvals;
use crate::runtime::EventSink;

/// Shown as the "server" on approval prompts.
pub const SOURCE: &str = "computer";
pub const TOOL_NAMES: &[&str] = &["run_command", "write_file", "read_file", "edit_file"];

const DEFAULT_TIMEOUT_S: u64 = 600;
const MAX_TIMEOUT_S: u64 = 24 * 60 * 60;
const READ_DEFAULT_LINES: usize = 400;
const READ_MAX_LINES: usize = 2_000;
const READ_MAX_CHARS: usize = 60_000;
const MAX_WRITE_BYTES: usize = 10 * 1024 * 1024;

/// Files the tools touched, so the UI may open or reveal them.
#[derive(Default)]
pub struct Touched(Mutex<HashSet<PathBuf>>);

impl Touched {
    pub fn add(&self, p: &Path) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(p.to_path_buf());
    }
    pub fn contains(&self, p: &Path) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).contains(p)
    }
}

/// How often the tools ask first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Approval {
    /// Every file change outside the scratch folder asks, and risky commands.
    Supervised,
    /// File changes in the chat's folders run; risky commands ask.
    #[default]
    AcceptEdits,
    /// Everything runs, except reading secrets and changing keys, startup
    /// programs or Sarvam's settings.
    Auto,
}

impl std::str::FromStr for Approval {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "supervised" => Ok(Approval::Supervised),
            "accept_edits" => Ok(Approval::AcceptEdits),
            "auto" => Ok(Approval::Auto),
            other => Err(format!("unknown approval mode '{other}'")),
        }
    }
}

/// Everything the tools of one run share.
#[derive(Clone)]
pub struct Ctx {
    pub info: Arc<ShellInfo>,
    pub ws: Workspace,
    pub approval: Approval,
    /// Plan mode: no file tools, and commands that may change files ask.
    pub plan: bool,
    pub sink: EventSink,
    pub approvals: Arc<Approvals>,
    pub cancel: CancellationToken,
    pub touched: Arc<Touched>,
    /// Run commands at Low integrity (Windows): they can write only to the scratch folder.
    pub sandbox: bool,
    /// Where write_file / edit_file record changes for undo.
    pub changes: Option<super::changes::ChangeLog>,
}

impl Ctx {
    /// Back up `path` before a change.
    fn before_change(&self, path: &Path) -> Result<Option<super::changes::Before>, ToolError> {
        match &self.changes {
            Some(log) => log
                .before(path)
                .map(Some)
                .map_err(|e| ToolError::execution(format!("can't back up {} before changing it: {e}", path.display()))),
            None => Ok(None),
        }
    }

    async fn record_change(&self, path: &Path, before: Option<super::changes::Before>, written: &[u8]) {
        if let (Some(log), Some(b)) = (&self.changes, before) {
            if let Err(e) = log.record(path, b, written).await {
                eprintln!("sarvam-desktop: could not record a file change: {e}");
            }
        }
    }
    /// `~` and relative paths resolved against the default folder.
    fn resolve(&self, raw: &str) -> Result<PathBuf, ToolError> {
        let raw = raw.trim().trim_matches('"');
        if raw.is_empty() {
            return Err(ToolError::InvalidArguments("path is empty".into()));
        }
        let p = if raw == "~" {
            self.ws.home.clone()
        } else if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
            self.ws.home.join(rest)
        } else {
            PathBuf::from(raw)
        };
        let p = if p.is_absolute() { p } else { self.ws.cwd.join(p) };
        // `a\..\b` and `\\?\` are resolved here so the policy sees the real target.
        Ok(policy::clean(&p))
    }

    async fn approve(&self, call_id: &str, name: &str, args: &Value, verdict: policy::Verdict) -> Result<(), ToolError> {
        let Some(reason) = verdict else { return Ok(()) };
        // Reading secrets and changing what runs automatically or Sarvam's own
        // settings ask even when the project runs commands without asking.
        if self.approval == Approval::Auto && !policy::asks_with_auto_run(&reason) {
            return Ok(());
        }
        let req = ApprovalRequest { call_id, name, server: SOURCE, tool: name, args, reason: Some(reason) };
        if request_approval(&self.approvals, &self.sink, &self.cancel, APPROVAL_TIMEOUT, req).await {
            Ok(())
        } else {
            Err(ToolError::Denied)
        }
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    args.get(key).and_then(Value::as_str).ok_or_else(|| ToolError::InvalidArguments(format!("`{key}` is required")))
}

/// Register the tools. Plan mode leaves out the file-changing ones.
pub fn register(reg: &mut ToolRegistry, ctx: &Ctx) {
    reg.register(Arc::new(RunCommand(ctx.clone())));
    reg.register(Arc::new(ReadFile(ctx.clone())));
    if !ctx.plan {
        reg.register(Arc::new(WriteFile(ctx.clone())));
        reg.register(Arc::new(EditFile(ctx.clone())));
    }
}

// ---------------------------------------------------------------------------
// run_command
// ---------------------------------------------------------------------------

pub struct RunCommand(pub Ctx);

#[async_trait]
impl Tool for RunCommand {
    fn name(&self) -> &str {
        "run_command"
    }
    fn description(&self) -> &str {
        "Run a shell command on the user's computer and return its exit code and output. Each call starts a new \
         process. Use it for any counting, calculation, file listing, searching, parsing, conversion, copying or \
         replacing, and to run scripts written with write_file. Long output is shortened to the first and last lines, \
         and the full output is saved to a file."
    }
    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": {"type": "string", "description": "The command or script text to run in the shell."},
                "cwd": {"type": "string", "description": "Folder to run in. Defaults to the chat's default folder."},
                "timeout_seconds": {"type": "integer", "description": "Stop the command after this many seconds (default 600)."},
                "description": {"type": "string", "description": "A few words saying what the command does, shown to the user."}
            },
            "required": ["command"]
        })
    }
    async fn execute(&self, args: Value) -> Result<String, ToolError> {
        self.execute_call("", args).await
    }
    async fn execute_call(&self, call_id: &str, args: Value) -> Result<String, ToolError> {
        let ctx = &self.0;
        let command = str_arg(&args, "command")?;
        if command.trim().is_empty() {
            return Err(ToolError::InvalidArguments("command is empty".into()));
        }
        let cwd = match args.get("cwd").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            Some(c) => ctx.resolve(c)?,
            None => ctx.ws.cwd.clone(),
        };
        let timeout = args.get("timeout_seconds").and_then(Value::as_u64).unwrap_or(DEFAULT_TIMEOUT_S).clamp(1, MAX_TIMEOUT_S);
        let mut verdict = policy::check_command(command, &cwd, &ctx.ws);
        // In the sandbox a command can only change the scratch folder, but it
        // can still read any file and use the network. Those reasons still ask.
        if ctx.sandbox && verdict.as_deref().is_some_and(|v| !policy::asks_in_sandbox(v)) {
            verdict = None;
        }
        // The sandbox already keeps writes in the scratch folder.
        if ctx.plan && !ctx.sandbox && (verdict.is_some() || policy::may_write(command)) {
            verdict = Some(match verdict {
                Some(v) => format!("{}: {v}", policy::PLAN_WRITES),
                None => policy::PLAN_WRITES.into(),
            });
        }
        ctx.approve(call_id, self.name(), &args, verdict).await?;

        let (sink, id) = (ctx.sink.clone(), call_id.to_string());
        let on_chunk: OnChunk = Arc::new(move |chunk| sink(UiEvent::App(AppEvent::ToolOutput { call_id: id.clone(), chunk })));
        let run_id = if call_id.is_empty() { uuid::Uuid::new_v4().simple().to_string() } else { sanitize(call_id) };
        let spec = RunSpec {
            command,
            cwd: &cwd,
            timeout: Duration::from_secs(timeout),
            scratch: &ctx.ws.scratch,
            id: &run_id,
            sandbox: ctx.sandbox,
        };
        let r = exec::run(&ctx.info.shell, spec, &ctx.cancel, on_chunk).await.map_err(ToolError::Execution)?;
        if let Some(log) = &r.log {
            ctx.touched.add(log);
        }
        let out = crate::compress::compress(&r.summary);
        if r.success() {
            Ok(out)
        } else {
            Err(ToolError::Execution(out))
        }
    }
}

/// File-name-safe id from a tool call id.
fn sanitize(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(64).collect::<String>()
}

// ---------------------------------------------------------------------------
// write_file
// ---------------------------------------------------------------------------

pub struct WriteFile(pub Ctx);

#[async_trait]
impl Tool for WriteFile {
    fn name(&self) -> &str {
        "write_file"
    }
    fn description(&self) -> &str {
        "Create or overwrite a text file (a script, data or a document) with the given content. Parent folders are \
         created. Put temporary scripts in the scratch folder."
    }
    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "File path. Relative paths start in the default folder."},
                "content": {"type": "string", "description": "The full file content."}
            },
            "required": ["path", "content"]
        })
    }
    async fn execute(&self, args: Value) -> Result<String, ToolError> {
        self.execute_call("", args).await
    }
    async fn execute_call(&self, call_id: &str, args: Value) -> Result<String, ToolError> {
        let ctx = &self.0;
        let path = ctx.resolve(str_arg(&args, "path")?)?;
        let content = str_arg(&args, "content")?;
        if content.len() > MAX_WRITE_BYTES {
            return Err(ToolError::InvalidArguments("content is larger than 10 MB; write it with a script instead".into()));
        }
        if path.is_dir() {
            return Err(ToolError::execution(format!("{} is a folder", path.display())));
        }
        let in_scratch = path.starts_with(&ctx.ws.scratch);
        let verdict = policy::check_write(&path, &ctx.ws);
        let verdict = match ctx.approval {
            Approval::Supervised if !in_scratch => verdict.or_else(|| Some(policy::FILE_CHANGE.into())),
            Approval::AcceptEdits | Approval::Auto if policy::in_chat_folders(&path, &ctx.ws) => {
                verdict.filter(|v| v != policy::REPLACES)
            }
            _ => verdict,
        };
        ctx.approve(call_id, self.name(), &args, verdict).await?;
        let existed = path.exists();
        let mut bytes = Vec::with_capacity(content.len() + 3);
        // Windows PowerShell 5.1 reads BOM-less scripts as ANSI.
        let is_ps1 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ps1") || e.eq_ignore_ascii_case("psm1"));
        if is_ps1 && !content.is_ascii() && !content.starts_with('\u{feff}') {
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        bytes.extend_from_slice(content.as_bytes());
        // Scratch files are temporary; only real files are tracked for undo.
        let before = if path.starts_with(&ctx.ws.scratch) { None } else { ctx.before_change(&path)? };
        let (p, data) = (path.clone(), bytes.clone());
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&p, data)
        })
        .await
        .map_err(|e| ToolError::execution(e.to_string()))?
        .map_err(|e| ToolError::execution(format!("can't write {}: {e}", path.display())))?;
        ctx.record_change(&path, before, &bytes).await;
        ctx.touched.add(&path);
        let lines = content.lines().count();
        Ok(format!(
            "{} {} ({} lines, {} bytes).",
            if existed { "Replaced" } else { "Created" },
            path.display(),
            lines,
            content.len()
        ))
    }
}

// ---------------------------------------------------------------------------
// read_file
// ---------------------------------------------------------------------------

pub struct ReadFile(pub Ctx);

#[async_trait]
impl Tool for ReadFile {
    fn name(&self) -> &str {
        "read_file"
    }
    fn description(&self) -> &str {
        "Read lines of a text file, with line numbers. Use offset and limit to read large files in parts. For binary \
         files (Excel, PDF, images) write a script instead."
    }
    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "File path. Relative paths start in the default folder."},
                "offset": {"type": "integer", "description": "First line to read, starting at 1 (default 1)."},
                "limit": {"type": "integer", "description": "Number of lines to read (default 400, at most 2000)."}
            },
            "required": ["path"]
        })
    }
    async fn execute(&self, args: Value) -> Result<String, ToolError> {
        self.execute_call("", args).await
    }
    async fn execute_call(&self, call_id: &str, args: Value) -> Result<String, ToolError> {
        let ctx = &self.0;
        let path = ctx.resolve(str_arg(&args, "path")?)?;
        ctx.approve(call_id, self.name(), &args, policy::check_read(&path)).await?;
        let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
        let limit = (args.get("limit").and_then(Value::as_u64).unwrap_or(READ_DEFAULT_LINES as u64) as usize).clamp(1, READ_MAX_LINES);
        let p = path.clone();
        let bytes = tokio::task::spawn_blocking(move || std::fs::read(&p))
            .await
            .map_err(|e| ToolError::execution(e.to_string()))?
            .map_err(|e| ToolError::execution(format!("can't read {}: {e}", path.display())))?;
        let Some(text) = crate::attachments::decode_text(&bytes) else {
            return Err(ToolError::execution(format!(
                "{} is not a text file. Write a script to read it (for example with Python).",
                path.display()
            )));
        };
        ctx.touched.add(&path);
        let total = text.lines().count();
        let mut out = String::new();
        let mut shown = 0;
        for (i, line) in text.lines().enumerate().skip(offset - 1).take(limit) {
            let line = if line.chars().count() > 2_000 { format!("{}… [line cut]", line.chars().take(2_000).collect::<String>()) } else { line.to_string() };
            if out.len() + line.len() > READ_MAX_CHARS {
                break;
            }
            out.push_str(&format!("{:>6}  {line}\n", i + 1));
            shown += 1;
        }
        let last = offset - 1 + shown;
        let header = if total == 0 {
            format!("{} is empty.", path.display())
        } else if shown == 0 {
            format!("{} has {total} lines; line {offset} is past the end.", path.display())
        } else {
            format!("{}: lines {offset}-{last} of {total}.", path.display())
        };
        let more = if last < total { format!("\n[{} more lines. Read on with offset {}.]", total - last, last + 1) } else { String::new() };
        Ok(format!("{header}\n{}{more}", out.trim_end_matches('\n')))
    }
}

// ---------------------------------------------------------------------------
// edit_file
// ---------------------------------------------------------------------------

pub struct EditFile(pub Ctx);

#[async_trait]
impl Tool for EditFile {
    fn name(&self) -> &str {
        "edit_file"
    }
    fn description(&self) -> &str {
        "Replace exact text in a text file. old_text must match exactly once unless replace_all is true. For many \
         or pattern-based replacements, write a script instead."
    }
    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {"type": "string", "description": "File path. Relative paths start in the default folder."},
                "old_text": {"type": "string", "description": "Exact text to find."},
                "new_text": {"type": "string", "description": "Text to put in its place."},
                "replace_all": {"type": "boolean", "description": "Replace every match (default false)."}
            },
            "required": ["path", "old_text", "new_text"]
        })
    }
    async fn execute(&self, args: Value) -> Result<String, ToolError> {
        self.execute_call("", args).await
    }
    async fn execute_call(&self, call_id: &str, args: Value) -> Result<String, ToolError> {
        let ctx = &self.0;
        let path = ctx.resolve(str_arg(&args, "path")?)?;
        let old = str_arg(&args, "old_text")?;
        let new = str_arg(&args, "new_text")?;
        let all = args.get("replace_all").and_then(Value::as_bool).unwrap_or(false);
        if old.is_empty() {
            return Err(ToolError::InvalidArguments("old_text is empty".into()));
        }
        // Ask before reading, so "not found" errors can't be used to probe a
        // file the user hasn't allowed.
        let verdict = policy::check_edit(&path, &ctx.ws);
        let verdict = if ctx.approval == Approval::Supervised && !path.starts_with(&ctx.ws.scratch) {
            verdict.or_else(|| Some(policy::FILE_CHANGE.into()))
        } else {
            verdict
        };
        ctx.approve(call_id, self.name(), &args, verdict).await?;
        let size = std::fs::metadata(&path).map_err(|e| ToolError::execution(format!("can't read {}: {e}", path.display())))?.len();
        if size > MAX_WRITE_BYTES as u64 {
            return Err(ToolError::execution(format!("{} is larger than 10 MB; edit it with a script instead", path.display())));
        }
        let bytes = std::fs::read(&path).map_err(|e| ToolError::execution(format!("can't read {}: {e}", path.display())))?;
        let had_bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
        let text = crate::attachments::decode_text(&bytes)
            .ok_or_else(|| ToolError::execution(format!("{} is not a text file", path.display())))?;
        // Match either line ending style.
        let (old_n, new_n) = if text.contains("\r\n") && !old.contains("\r\n") {
            // `new` may already use \r\n; don't turn it into \r\r\n.
            (old.replace('\n', "\r\n"), new.replace("\r\n", "\n").replace('\n', "\r\n"))
        } else {
            (old.to_string(), new.to_string())
        };
        let count = text.matches(&old_n).count();
        if count == 0 {
            return Err(ToolError::execution(format!("old_text was not found in {}", path.display())));
        }
        if count > 1 && !all {
            return Err(ToolError::execution(format!(
                "old_text matches {count} places in {}; add more context or set replace_all",
                path.display()
            )));
        }
        let updated = if all { text.replace(&old_n, &new_n) } else { text.replacen(&old_n, &new_n, 1) };
        let mut out = if had_bom { vec![0xEF, 0xBB, 0xBF] } else { Vec::new() };
        out.extend_from_slice(updated.as_bytes());
        let before = if path.starts_with(&ctx.ws.scratch) { None } else { ctx.before_change(&path)? };
        std::fs::write(&path, &out).map_err(|e| ToolError::execution(format!("can't write {}: {e}", path.display())))?;
        ctx.record_change(&path, before, &out).await;
        ctx.touched.add(&path);
        let n = if all { count } else { 1 };
        Ok(format!("Replaced {n} {} in {}.", if n == 1 { "match" } else { "matches" }, path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    struct H {
        ctx: Ctx,
        events: Arc<StdMutex<Vec<UiEvent>>>,
        _dir: tempfile::TempDir,
    }

    /// `decide`: how the fake user answers approval prompts.
    fn h(decide: Option<bool>, approval: Approval) -> H {
        let dir = tempfile::tempdir().unwrap();
        let scratch = dir.path().join("scratch");
        std::fs::create_dir_all(&scratch).unwrap();
        let approvals = Arc::new(Approvals::default());
        let events = Arc::new(StdMutex::new(Vec::new()));
        let (ev, ap) = (events.clone(), approvals.clone());
        let sink: EventSink = Arc::new(move |e: UiEvent| {
            if let (Some(allow), UiEvent::App(AppEvent::ToolApprovalRequired { approval_id, .. })) = (decide, &e) {
                let (ap, id) = (ap.clone(), approval_id.clone());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    ap.resolve(&id, allow);
                });
            }
            ev.lock().unwrap().push(e);
        });
        let ctx = Ctx {
            info: Arc::new(ShellInfo { shell: super::super::Shell::detect(), runtimes: vec![], python_packages: vec![] }),
            ws: Workspace { scratch: scratch.clone(), cwd: dir.path().to_path_buf(), home: dir.path().to_path_buf(), app_data: dir.path().join("app") },
            approval,
            plan: false,
            sink,
            approvals,
            cancel: CancellationToken::new(),
            touched: Arc::new(Touched::default()),
            sandbox: false,
            changes: None,
        };
        H { ctx, events, _dir: dir }
    }

    fn prompts(h: &H) -> Vec<String> {
        h.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                UiEvent::App(AppEvent::ToolApprovalRequired { reason, .. }) => reason.clone(),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn write_read_edit_round_trip() {
        let h = h(None, Approval::AcceptEdits);
        let w = WriteFile(h.ctx.clone());
        let out = w.execute_call("c1", json!({"path": "notes/a.txt", "content": "one\ntwo\nthree\ntwo\n"})).await.unwrap();
        assert!(out.starts_with("Created") && out.contains("4 lines"), "{out}");
        let r = ReadFile(h.ctx.clone());
        let out = r.execute(json!({"path": "notes/a.txt", "offset": 2, "limit": 2})).await.unwrap();
        assert!(out.contains("lines 2-3 of 4") && out.contains("     2  two\n     3  three"), "{out}");
        assert!(out.contains("Read on with offset 4"));

        let e = EditFile(h.ctx.clone());
        let err = e.execute_call("c2", json!({"path": "notes/a.txt", "old_text": "two", "new_text": "2"})).await.unwrap_err();
        assert!(err.to_string().contains("matches 2 places"));
        e.execute_call("c3", json!({"path": "notes/a.txt", "old_text": "two", "new_text": "2", "replace_all": true})).await.unwrap();
        let path = h.ctx.ws.cwd.join("notes/a.txt");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n2\nthree\n2\n");
        assert!(h.ctx.touched.contains(&path));
        assert!(prompts(&h).is_empty(), "new files and edits don't ask");
    }

    #[tokio::test]
    async fn overwriting_an_existing_file_asks_and_respects_deny() {
        let h = h(Some(false), Approval::Supervised);
        let path = h.ctx.ws.cwd.join("report.txt");
        std::fs::write(&path, "keep me").unwrap();
        let err = WriteFile(h.ctx.clone()).execute_call("c1", json!({"path": path, "content": "gone"})).await.unwrap_err();
        assert_eq!(err, ToolError::Denied);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "keep me");
        assert_eq!(prompts(&h), vec!["Replaces an existing file".to_string()]);
    }

    #[tokio::test]
    async fn risky_command_asks_and_auto_run_skips_the_prompt() {
        let h1 = h(Some(false), Approval::AcceptEdits);
        std::fs::write(h1.ctx.ws.cwd.join("x.txt"), "x").unwrap();
        let cmd = if h1.ctx.info.shell.is_powershell() { "Remove-Item x.txt" } else { "rm x.txt" };
        let err = RunCommand(h1.ctx.clone()).execute_call("c1", json!({"command": cmd})).await.unwrap_err();
        assert_eq!(err, ToolError::Denied);
        assert!(h1.ctx.ws.cwd.join("x.txt").exists());

        let h2 = h(None, Approval::Auto);
        std::fs::write(h2.ctx.ws.cwd.join("x.txt"), "x").unwrap();
        RunCommand(h2.ctx.clone()).execute_call("c1", json!({"command": cmd})).await.unwrap();
        assert!(!h2.ctx.ws.cwd.join("x.txt").exists());
        assert!(prompts(&h2).is_empty());
    }

    #[tokio::test]
    async fn counting_streams_output_and_saves_the_full_log() {
        let h = h(None, Approval::AcceptEdits);
        let cmd = if h.ctx.info.shell.is_powershell() { "1..5000 | ForEach-Object { $_ }" } else { "seq 1 5000" };
        let out = RunCommand(h.ctx.clone()).execute_call("call_9", json!({"command": cmd})).await.unwrap();
        assert!(out.contains("Output: 5000 lines"), "{out}");
        let log = h.ctx.ws.scratch.join("outputs").join("call_9.log");
        assert!(out.contains(&log.display().to_string()));
        assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 5000);
        let live: String = h
            .events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                UiEvent::App(AppEvent::ToolOutput { chunk, .. }) => Some(chunk.clone()),
                _ => None,
            })
            .collect();
        assert!(live.contains("4999"));
    }

    #[tokio::test]
    async fn failing_command_is_an_error_with_output() {
        let h = h(None, Approval::AcceptEdits);
        let cmd = if h.ctx.info.shell.is_powershell() { "Write-Error 'boom'" } else { "echo boom >&2; exit 4" };
        let err = RunCommand(h.ctx.clone()).execute_call("c1", json!({"command": cmd})).await.unwrap_err();
        assert!(err.to_string().contains("boom"), "{err}");
    }

    #[tokio::test]
    async fn reading_keys_asks_even_with_auto_run() {
        let h = h(Some(false), Approval::Auto);
        let key = h.ctx.ws.home.join(".ssh").join("id_ed25519");
        std::fs::create_dir_all(key.parent().unwrap()).unwrap();
        std::fs::write(&key, "PRIVATE").unwrap();
        let err = ReadFile(h.ctx.clone()).execute_call("c1", json!({"path": "~/.ssh/id_ed25519"})).await.unwrap_err();
        assert_eq!(err, ToolError::Denied);
        assert_eq!(prompts(&h), vec![policy::SECRETS.to_string()]);
    }

    #[tokio::test]
    async fn edits_outside_the_folders_ask_before_reading() {
        let h = h(Some(false), Approval::AcceptEdits);
        let outside = tempfile::tempdir().unwrap();
        let f = outside.path().join("cfg.txt");
        std::fs::write(&f, "a").unwrap();
        let err = EditFile(h.ctx.clone())
            .execute_call("c1", json!({"path": f, "old_text": "zzz", "new_text": "b"}))
            .await
            .unwrap_err();
        assert_eq!(err, ToolError::Denied, "asked before saying old_text wasn't found");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "a");
    }

    #[tokio::test]
    async fn crlf_new_text_is_not_doubled() {
        let h = h(None, Approval::AcceptEdits);
        let path = h.ctx.ws.cwd.join("w.txt");
        std::fs::write(&path, "one\r\ntwo\r\n").unwrap();
        EditFile(h.ctx.clone())
            .execute_call("c1", json!({"path": "w.txt", "old_text": "one\ntwo", "new_text": "1\r\n2"}))
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "1\r\n2\r\n");
    }

    #[tokio::test]
    async fn approval_levels_for_file_changes() {
        let h1 = h(None, Approval::AcceptEdits);
        std::fs::write(h1.ctx.ws.cwd.join("r.txt"), "old").unwrap();
        WriteFile(h1.ctx.clone()).execute_call("c1", json!({"path": "r.txt", "content": "new"})).await.unwrap();
        assert!(prompts(&h1).is_empty(), "accept edits overwrites in the chat's folder");

        let h2 = h(Some(false), Approval::Supervised);
        let err = WriteFile(h2.ctx.clone()).execute_call("c1", json!({"path": "n.txt", "content": "x"})).await.unwrap_err();
        assert_eq!(err, ToolError::Denied);
        assert_eq!(prompts(&h2), vec![policy::FILE_CHANGE.to_string()]);
        let tmp = h2.ctx.ws.scratch.join("t.py");
        WriteFile(h2.ctx.clone()).execute_call("c2", json!({"path": tmp, "content": "x"})).await.unwrap();
        assert_eq!(prompts(&h2).len(), 1, "scratch files don't ask");
    }

    #[tokio::test]
    async fn plan_mode_is_read_only() {
        let mut h = h(Some(false), Approval::Auto);
        h.ctx.plan = true;
        let mut reg = ToolRegistry::new();
        register(&mut reg, &h.ctx);
        assert!(reg.get("write_file").is_none() && reg.get("edit_file").is_none() && reg.get("read_file").is_some());
        let cmd = if h.ctx.info.shell.is_powershell() { "'x' | Set-Content a.txt" } else { "echo x > a.txt" };
        let err = RunCommand(h.ctx.clone()).execute_call("c1", json!({"command": cmd})).await.unwrap_err();
        assert_eq!(err, ToolError::Denied, "asks even with approve-for-me");
        assert!(!h.ctx.ws.cwd.join("a.txt").exists());
    }
}
