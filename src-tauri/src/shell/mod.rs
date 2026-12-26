//! Built-in computer tools: run commands and read, write and edit files.
//!
//! The model plans and talks; data work (counting, parsing, converting,
//! copying, replacing) is done by writing a command or a small script and
//! running it here.

pub mod changes;
pub mod exec;
pub mod policy;
#[cfg(windows)]
pub mod sandbox;
pub mod tools;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

pub use exec::Shell;

/// A language or tool found on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runtime {
    pub name: &'static str,
    /// Command to call it with (e.g. `python`, `py`).
    pub command: String,
    /// First line of its version output.
    pub version: String,
}

/// What the commands can use, detected once per app run.
#[derive(Debug, Clone)]
pub struct ShellInfo {
    pub shell: Shell,
    pub runtimes: Vec<Runtime>,
    /// Python packages found (for spreadsheets, documents, data).
    pub python_packages: Vec<String>,
}

impl ShellInfo {
    pub fn has(&self, name: &str) -> bool {
        self.runtimes.iter().any(|r| r.name == name)
    }

    pub fn python(&self) -> Option<&Runtime> {
        self.runtimes.iter().find(|r| r.name == "Python")
    }
}

/// (display name, commands to try, version argument, text the output must contain)
const PROBES: &[(&str, &[&str], &str, &str)] = &[
    ("Python", &["python", "python3", "py"], "--version", "Python 3"),
    ("Node.js", &["node"], "--version", "v"),
    ("Git", &["git"], "--version", "git version"),
    ("Deno", &["deno"], "--version", "deno"),
    ("Bun", &["bun"], "--version", "."),
    ("Java", &["java"], "-version", "version"),
    ("Go", &["go"], "version", "go version"),
    ("Rust", &["rustc"], "--version", "rustc"),
    (".NET", &["dotnet"], "--version", "."),
    ("Ruby", &["ruby"], "--version", "ruby"),
    ("Perl", &["perl"], "--version", "perl"),
    ("PHP", &["php"], "--version", "PHP"),
    ("R", &["Rscript"], "--version", "R"),
    ("uv", &["uv"], "--version", "uv"),
];

/// Python packages worth knowing about for data work.
const PY_PACKAGES: &[&str] =
    &["pandas", "numpy", "openpyxl", "xlrd", "docx", "pptx", "pypdf", "PyPDF2", "fitz", "requests", "bs4", "PIL", "matplotlib"];

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

async fn output_of(program: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    cmd.env("PYTHONIOENCODING", "utf-8");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = tokio::time::timeout(Duration::from_secs(6), cmd.output()).await.ok()?.ok()?;
    if !out.status.success() {
        return None;
    }
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Some(text.trim().to_string())
}

fn locate(cmd: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        let p = crate::mcp::config::resolve_command(cmd).ok()?;
        // The Microsoft Store "python" alias is a stub that opens the Store.
        let stub = p.to_string_lossy().to_lowercase().contains("\\windowsapps\\") && cmd.starts_with("python");
        (!stub).then_some(p)
    } else {
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path).map(|d| d.join(cmd)).find(|p| p.is_file())
    }
}

async fn probe(name: &'static str, commands: &[&str], arg: &str, expect: &str) -> Option<Runtime> {
    for c in commands {
        let Some(path) = locate(c) else { continue };
        let Some(text) = output_of(&path, &[arg]).await else { continue };
        if text.contains(expect) {
            let version = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
            return Some(Runtime { name, command: c.to_string(), version });
        }
    }
    None
}

/// Detect the shell, languages and Python packages.
pub async fn detect() -> ShellInfo {
    let shell = Shell::detect();
    let found = futures::future::join_all(PROBES.iter().map(|(n, c, a, e)| probe(n, c, a, e))).await;
    let runtimes: Vec<Runtime> = found.into_iter().flatten().collect();
    let mut python_packages = Vec::new();
    if let Some(py) = runtimes.iter().find(|r| r.name == "Python") {
        if let Some(path) = locate(&py.command) {
            let list = PY_PACKAGES.iter().map(|p| format!("'{p}'")).collect::<Vec<_>>().join(",");
            let code = format!("import importlib.util as u; print(','.join(m for m in [{list}] if u.find_spec(m)))");
            if let Some(out) = output_of(&path, &["-c", &code]).await {
                python_packages = out.lines().last().unwrap_or("").split(',').filter(|s| !s.is_empty()).map(str::to_string).collect();
            }
        }
    }
    ShellInfo { shell, runtimes, python_packages }
}

/// Where this chat's commands run.
#[derive(Debug, Clone)]
pub struct Workspace {
    /// Scratch folder for temporary scripts and outputs.
    pub scratch: PathBuf,
    /// Default folder for commands: the project folder, else the scratch folder.
    pub cwd: PathBuf,
    pub home: PathBuf,
    /// Sarvam's own folder (`~/.sarvam`): settings, skills, plugins. Changes
    /// to it always ask, except in the chats' scratch folders under `work/`.
    pub app_data: PathBuf,
}

/// System prompt section that explains the tools and how to use them.
pub fn prompt(info: &ShellInfo, ws: &Workspace, sandbox: bool) -> String {
    let sandbox_note = if sandbox {
        "\n- Commands run in a sandbox: they can read any file but can write only inside the scratch folder, and \
         installing software won't work. To create or change files anywhere else, use `write_file` or `edit_file`; \
         the user can undo those."
    } else {
        ""
    };
    let os = if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    };
    let mut langs: Vec<String> = info.runtimes.iter().map(|r| format!("{} (`{}`: {})", r.name, r.command, r.version)).collect();
    if langs.is_empty() {
        langs.push("none besides the shell".into());
    }
    let python = match info.python() {
        Some(py) => {
            let pk = if info.python_packages.is_empty() {
                "no data packages".to_string()
            } else {
                info.python_packages.join(", ")
            };
            format!(
                "Python is available as `{}`. Installed packages: {pk}. Prefer Python for parsing, data and file work. \
                 If a package is missing, either use what is installed or ask before installing it.",
                py.command
            )
        }
        None => format!(
            "Python is not installed. Use {} instead (it can read CSV, JSON, XML and text, and Excel through COM on Windows). \
             Do not install Python or other software unless the user asks.",
            info.shell.label()
        ),
    };
    format!(
        "You can work on the user's computer with these tools: `run_command` (runs {shell} on {os}), `write_file`, \
         `read_file` and `edit_file`.\n\n\
         How to work:\n\
         - Think and plan in your reply, but do the work with tools. Never count, calculate, sort, parse, convert, \
         copy or find-and-replace data in your head. Write a command or a short script, run it, and report what it printed. \
         For example, to list the numbers 1 to 100000, run a loop; don't type them.\n\
         - For anything longer than one line, write a script with `write_file` into the scratch folder, then run it.\n\
         - Check results by running them. If a command fails, read the error, fix the script and run it again.\n\
         - Before saying what a file, folder or codebase contains, read it, and say which files you checked. For \
         questions about a project, list the whole folder first (including backend, config and test folders) \
         instead of judging from one part or from the README.\n\
         - Don't paste code or file contents into the reply. Write code with `write_file`, run it, and report the \
         result and the file path in one line. Show code only if the user asks to see it.\n\
         - Keep text between tool calls to one short sentence. If you were wrong, correct it once without long \
         apologies, and don't repeat what you already wrote.\n\
         - Read only what you need: filter with Select-String/grep, read files in ranges, count lines before printing them.\n\
         - Long output is cut down for you; the full output is saved to a file you can search.\n\
         - Ask the user when the request is unclear or before doing something they didn't ask for.\n\
         - Some actions (deleting, moving, installing, registry or system changes, reading keys or passwords, \
         sending data over the network, changing existing files) need the user's approval. \
         If the user denies one, don't try another way to do the same thing; ask what they want instead.\n\n\
         Environment:\n\
         - Shell: {shell}. Commands run in a new process each time, so `cd` and variables don't carry over; use absolute paths.\n\
         - Default folder: {cwd}\n\
         - Scratch folder for temporary scripts and files: {scratch}\n\
         - The user's home folder: {home}. Commands may use any folder by its full path.\n\
         - Languages and tools: {langs}.\n\
         - {python}{sandbox_note}",
        shell = info.shell.label(),
        cwd = ws.cwd.display(),
        scratch = ws.scratch.display(),
        home = ws.home.display(),
        langs = langs.join("; "),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_mentions_folders_and_fallback() {
        let info = ShellInfo { shell: Shell::detect(), runtimes: vec![], python_packages: vec![] };
        let ws = Workspace { scratch: "S:/scratch".into(), cwd: "S:/proj".into(), home: "S:/home".into(), app_data: "S:/app".into() };
        let p = prompt(&info, &ws, false);
        assert!(p.contains("Default folder: S:/proj"));
        assert!(p.contains("Scratch folder for temporary scripts and files: S:/scratch"));
        assert!(p.contains("Python is not installed"));
        assert!(p.contains("Never count"));
        assert!(p.contains("say which files you checked"));
        assert!(!p.contains("sandbox"));
        assert!(prompt(&info, &ws, true).contains("Commands run in a sandbox"));
        let info = ShellInfo {
            shell: Shell::detect(),
            runtimes: vec![Runtime { name: "Python", command: "py".into(), version: "Python 3.12.1".into() }],
            python_packages: vec!["openpyxl".into()],
        };
        let p = prompt(&info, &ws, false);
        assert!(p.contains("Python is available as `py`. Installed packages: openpyxl"));
    }

    #[tokio::test]
    async fn detection_finds_a_shell() {
        let info = detect().await;
        assert!(info.shell.program.to_string_lossy().len() > 1);
    }
}
