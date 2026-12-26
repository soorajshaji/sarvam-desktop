//! Code graph for project folders, using colbymchenry/codegraph.
//!
//! The index lives on the project's drive at `<drive>:\.sarvam\codegraph\<slot>\`
//! and `<project>\.codegraph` is a junction to it. Each run in a project with a
//! ready graph gets the `codegraph_explore` tool (no approval: it only reads),
//! a rule to use it first, and codegraph's context for the user's request.

pub mod cli;
pub mod install;
pub mod link;
pub mod manager;
pub mod paths;
pub mod registry;

use std::path::Path;
use std::sync::Arc;

use sarvam_sdk::Tool;

pub use manager::{GraphInfo, Manager, Status};

use crate::mcp::adapter::McpTool;

/// Characters of `codegraph context` output added to a run's system prompt.
pub const CONTEXT_CHARS: usize = 12_000;
pub const EXPLORE: &str = "codegraph_explore";

/// What one run gets from the code graph.
pub struct RunGraph {
    pub tools: Vec<Arc<dyn Tool>>,
    pub prompt: String,
}

/// System prompt section for the graph's state.
pub fn prompt(status: &Status, explore: Option<&str>, context: Option<&str>) -> String {
    let context = context.map(str::trim).filter(|c| !c.is_empty());
    let mut parts = Vec::new();
    match (status, explore) {
        (Status::Ready, Some(tool)) => parts.push(format!(
            "Code graph: this project has a pre-built code graph (CodeGraph) of its symbols, calls and imports. \
             Always use it first: before reading, searching or editing code, call `{tool}` with what you need (a \
             question, or a symbol or file name). It returns the relevant source with line numbers, callers, callees \
             and what a change affects. Treat that source as already read: don't re-read those files or grep for the \
             same thing. Read a file directly only when the result flags it as stale or you need lines it didn't \
             return. After editing, call `{tool}` again to check what else the change affects."
        )),
        (Status::Ready, None) => {
            parts.push("Code graph: its server couldn't start this time; use the built-in tools.".to_string())
        }
        (Status::Indexing | Status::Unknown, _) => {
            parts.push("Code graph: still indexing this project; use the built-in tools for now.".to_string())
        }
        (Status::NotInstalled | Status::Error { .. }, _) => {
            parts.push("Code graph: not available for this project; use the built-in tools.".to_string())
        }
    }
    if let (Status::Ready, Some(c)) = (status, context) {
        parts.push(format!("Code graph context for this request (from CodeGraph; current source, already read):\n{c}"));
    }
    parts.join("\n\n")
}

/// Tools and prompt for a run in `project` answering `task`. Starts the
/// graph build in the background when it hasn't been checked yet.
pub async fn for_run(m: &Arc<Manager>, project: &Path, task: &str) -> RunGraph {
    let status = m.status(project);
    if status == Status::Unknown {
        let (m, p) = (m.clone(), project.to_path_buf());
        tauri::async_runtime::spawn(async move {
            m.ensure(&p).await;
        });
    }
    if status != Status::Ready {
        return RunGraph { tools: Vec::new(), prompt: prompt(&status, None, None) };
    }
    let tools = match m.tools(project).await {
        Ok(t) => t,
        Err(e) => {
            eprintln!("sarvam-desktop: codegraph server for {}: {e}", project.display());
            Vec::new()
        }
    };
    let tools: Vec<Arc<dyn Tool>> = tools
        .iter()
        // codegraph's own names (`codegraph_explore`) are clear and already valid.
        .map(|t| Arc::new(McpTool::new(t.tool.name.clone(), t)) as Arc<dyn Tool>)
        .collect();
    let explore = tools.iter().map(|t| t.name().to_string()).find(|n| n == EXPLORE);
    let context = match m.backend() {
        Some(b) => match b.context(project, task, CONTEXT_CHARS).await {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("sarvam-desktop: codegraph context for {}: {e}", project.display());
                None
            }
        },
        None => None,
    };
    RunGraph { prompt: prompt(&status, explore.as_deref(), context.as_deref()), tools }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegraph::manager::tests::{manager_with, Fake};
    use crate::mcp::config::ServerConfig;

    #[test]
    fn prompt_per_state() {
        let ready = prompt(&Status::Ready, Some("codegraph_explore"), Some("## Code Context\nfn a()"));
        assert!(ready.contains("call `codegraph_explore`"));
        assert!(ready.find("Always use it first").unwrap() < ready.find("Code graph context for this request").unwrap());
        assert!(ready.ends_with("## Code Context\nfn a()"));
        let no_ctx = prompt(&Status::Ready, Some("codegraph_explore"), Some("  "));
        assert!(!no_ctx.contains("context for this request"));
        assert!(prompt(&Status::Indexing, None, Some("CTX")).contains("still indexing"));
        assert!(!prompt(&Status::Indexing, None, Some("CTX")).contains("CTX"));
        assert!(prompt(&Status::NotInstalled, None, None).contains("not available"));
        assert!(prompt(&Status::Error { message: "e".into() }, None, None).contains("not available"));
        assert!(prompt(&Status::Ready, None, None).contains("couldn't start"));
    }

    /// mcp-echo stands in for `codegraph serve --mcp`.
    #[tokio::test]
    async fn ready_project_gets_tools_without_approval_and_context() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("proj");
        std::fs::create_dir_all(&p).unwrap();
        let exe = crate::mcp::manager::mcp_echo_path();
        let fake = Arc::new(Fake {
            server: Some(ServerConfig { command: Some(exe.display().to_string()), ..Default::default() }),
            ..Arc::try_unwrap(Fake::new("1")).ok().unwrap()
        });
        let m = Arc::new(manager_with(Some(fake.clone()), &dir.path().join("g")));

        let before = for_run(&m, &p, "fix login").await;
        assert!(before.tools.is_empty(), "not indexed yet");
        assert!(before.prompt.contains("still indexing"));

        m.ensure(&p).await;
        let run = for_run(&m, &p, "fix login").await;
        let mut names: Vec<_> = run.tools.iter().map(|t| t.name().to_string()).collect();
        names.sort();
        assert_eq!(names, vec!["add", "echo"], "server's own names, no approval gate");
        let out = run.tools.iter().find(|t| t.name() == "echo").unwrap().execute(serde_json::json!({"text": "hi"})).await.unwrap();
        assert_eq!(out, "hi");
        assert!(run.prompt.contains("**Query:** fix login"));
        assert!(fake.calls().contains(&"context:fix login".to_string()));
        // mcp-echo has no codegraph_explore, so the rule isn't promised.
        assert!(run.prompt.contains("couldn't start"));
        m.shutdown().await;
    }
}
