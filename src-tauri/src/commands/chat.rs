//! `send_message` and `stop_stream`.

use std::sync::Arc;

use sarvam_sdk::{ReasoningSetting, RunOptions, ToolRegistry};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::error::{CmdError, CmdResult};
use crate::events::UiEvent;
use crate::shell::tools::Approval;
use crate::runtime::{self, ChatJob, EventSink};
use crate::state::AppState;
use crate::storage::repo;

fn parse_reasoning(r: Option<&str>) -> CmdResult<ReasoningSetting> {
    r.unwrap_or("default").parse().map_err(CmdError::invalid)
}

/// Plan or edit, and how often tools ask. `None` approval: the project's setting.
#[derive(Clone, Copy)]
struct Turn {
    reasoning: ReasoningSetting,
    plan: bool,
    approval: Option<Approval>,
}

fn parse_turn(reasoning: Option<&str>, mode: Option<&str>, approval: Option<&str>) -> CmdResult<Turn> {
    let plan = match mode.unwrap_or("edit") {
        "plan" => true,
        "edit" => false,
        other => return Err(CmdError::invalid(format!("unknown mode '{other}'"))),
    };
    let approval = approval.map(str::parse).transpose().map_err(CmdError::invalid)?;
    Ok(Turn { reasoning: parse_reasoning(reasoning)?, plan, approval })
}

/// Added to the system prompt in plan mode.
const PLAN_PROMPT: &str = "Plan mode: read-only. Investigate with `read_file` and commands that only read, then reply \
     with a short numbered plan: what to change, in which files, and how to check it. Don't change files; the user \
     switches to Edit mode to carry out the plan.";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    pub run_id: String,
    pub thread_id: String,
}

/// Store the user message (creating the thread if `thread_id` is null) and
/// start a run. Returns immediately; events stream over `on_event`.
///
/// - `project_id` puts a new thread in a project.
/// - `edit_message_id` replaces that user message and everything after it.
/// - `attachment_ids` are files parsed by `read_dropped_files`.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    state: State<'_, AppState>,
    thread_id: Option<String>,
    project_id: Option<String>,
    prompt: String,
    model: String,
    reasoning: Option<String>,
    mode: Option<String>,
    approval: Option<String>,
    edit_message_id: Option<String>,
    attachment_ids: Option<Vec<String>>,
    on_event: Channel<UiEvent>,
) -> CmdResult<SendResult> {
    let ids = attachment_ids.unwrap_or_default();
    if prompt.trim().is_empty() && ids.is_empty() {
        return Err(CmdError::invalid("prompt is empty"));
    }
    if ids.len() > crate::attachments::MAX_FILES {
        return Err(CmdError::invalid(format!("Attach at most {} files per message", crate::attachments::MAX_FILES)));
    }
    if edit_message_id.is_some() && thread_id.is_none() {
        return Err(CmdError::invalid("editing needs a thread"));
    }
    let turn = check_run(&state, &model, reasoning.as_deref(), mode.as_deref(), approval.as_deref())?;
    let attachments = state.take_attachments(&ids).map_err(CmdError::invalid)?;
    let prepared = runtime::PreparedMessage {
        thread_id,
        project_id,
        prompt,
        model: model.clone(),
        edit_message_id,
        attachments: attachments.clone(),
    };
    let thread_id = match runtime::prepare_message(&state.db, prepared).await {
        Ok(id) => id,
        Err(e) => {
            // Keep the files so the user can send again.
            for a in attachments {
                state.stash_attachment(a);
            }
            return Err(e.into());
        }
    };
    start_run(app, &state, thread_id, model, turn, on_event).await
}

/// Drop the last reply in a thread and answer the last user message again,
/// possibly with a different model.
// Tauri commands take each IPC argument separately.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn regenerate_reply(
    app: AppHandle,
    state: State<'_, AppState>,
    thread_id: String,
    model: String,
    reasoning: Option<String>,
    mode: Option<String>,
    approval: Option<String>,
    on_event: Channel<UiEvent>,
) -> CmdResult<SendResult> {
    let turn = check_run(&state, &model, reasoning.as_deref(), mode.as_deref(), approval.as_deref())?;
    runtime::prepare_regenerate(&state.db, thread_id.clone(), model.clone()).await?;
    start_run(app, &state, thread_id, model, turn, on_event).await
}

/// Checks done before anything is stored.
fn check_run(state: &AppState, model: &str, reasoning: Option<&str>, mode: Option<&str>, approval: Option<&str>) -> CmdResult<Turn> {
    if model.trim().is_empty() {
        return Err(CmdError::invalid("model is empty"));
    }
    if state.client().is_none() {
        return Err(CmdError::no_key());
    }
    parse_turn(reasoning, mode, approval)
}

/// Run the agent on a thread whose history is ready.
async fn start_run(
    app: AppHandle,
    state: &AppState,
    thread_id: String,
    model: String,
    turn: Turn,
    on_event: Channel<UiEvent>,
) -> CmdResult<SendResult> {
    let client = state.client().ok_or_else(CmdError::no_key)?;
    let mut opts = RunOptions::new(model.clone(), state.max_tokens_for(&model));
    opts.reasoning = turn.reasoning;
    // No step limit: the run ends when the model answers, or the user presses Stop.
    opts.max_iterations = u32::MAX;

    let tid = thread_id.clone();
    let (title, project, user) = state
        .db
        .call(move |c| {
            let t = repo::get_thread(c, &tid)?;
            let title = t.as_ref().map(|t| t.title.clone()).unwrap_or_default();
            let project = match t.and_then(|t| t.project_id) {
                Some(p) => repo::get_project(c, &p)?,
                None => None,
            };
            // The reply answers the last user message; file changes are filed under it.
            let user = repo::get_messages(c, &tid)?.into_iter().rev().find(|m| m.role == "user");
            Ok((title, project, user))
        })
        .await?;
    let task = user.as_ref().and_then(|m| m.content.clone()).unwrap_or_default();
    let user_message_id = user.map(|m| m.id);
    // The project's folder, when it has one on disk: it gets a code graph.
    let graph_folder = project.as_ref().and_then(|p| p.folder.as_ref()).map(std::path::PathBuf::from).filter(|p| p.is_dir());

    // Unknown (not yet listed) models are assumed to support tools.
    let supports_tools = state.model(&model).map(|m| m.supports_tools).unwrap_or(true);
    let run_id = uuid::Uuid::new_v4().to_string();
    let cancel = state.register_run(&run_id);
    let channel = on_event.clone();
    let notifier = (!state.settings.get().mute_notifications).then(|| Notifier::new(app.clone(), title));
    let sink: EventSink = Arc::new(move |ev| {
        if let Some(n) = &notifier {
            n.observe(&ev);
        }
        // A closed webview just drops events; the run still persists.
        let _ = channel.send(ev);
    });
    let (tools, catalog) = if supports_tools {
        let mut connected = state.mcp.connected_tools();
        if let Some(allowed) = project.as_ref().and_then(|p| p.connectors.as_ref()) {
            connected.retain(|t| allowed.contains(&t.server));
        }
        let mut reg = runtime::mcp_registry(&connected, &sink, &state.approvals, &cancel);
        let skills = state.skills();
        let catalog = crate::skills::register(&mut reg, &skills);
        (reg, catalog)
    } else {
        (ToolRegistry::new(), Vec::new())
    };
    let mut tools = tools;
    let computer_prompt = if supports_tools {
        let ws = workspace(&app, state, &thread_id, project.as_ref())?;
        let info = state.shell_info().await;
        let sandbox = cfg!(windows) && state.settings.get().sandbox_commands;
        let changes = user_message_id.clone().map(|user_message_id| crate::shell::changes::ChangeLog {
            db: state.db.clone(),
            thread_id: thread_id.clone(),
            user_message_id,
            backups: ws.scratch.join(".backups"),
        });
        let ctx = crate::shell::tools::Ctx {
            info: info.clone(),
            ws: ws.clone(),
            approval: turn.approval.unwrap_or(if project.as_ref().is_some_and(|p| p.auto_run_commands) {
                Approval::Auto
            } else {
                Approval::AcceptEdits
            }),
            plan: turn.plan,
            sink: sink.clone(),
            approvals: state.approvals.clone(),
            cancel: cancel.clone(),
            touched: state.touched.clone(),
            sandbox,
            changes,
        };
        crate::shell::tools::register(&mut tools, &ctx);
        let mut p = crate::shell::prompt(&info, &ws, sandbox);
        if let Some(folder) = &graph_folder {
            // Read-only, so its tools run without approval (plan mode too).
            let graph = crate::codegraph::for_run(&state.codegraph, folder, &task).await;
            for t in graph.tools {
                tools.register(t);
            }
            p = format!("{p}\n\n{}", graph.prompt);
        }
        Some(p)
    } else {
        None
    };
    let project_ctx =
        project.as_ref().map(|p| crate::settings::ProjectContext { name: &p.name, instructions: &p.instructions });
    let system_prompt = crate::settings::system_prompt(&state.settings.get().profile, project_ctx, &catalog);
    let system_prompt = match (system_prompt, computer_prompt) {
        (Some(a), Some(b)) => Some(format!("{a}\n\n{b}")),
        (a, b) => a.or(b),
    };
    let system_prompt = match (system_prompt, turn.plan) {
        (Some(s), true) => Some(format!("{s}\n\n{PLAN_PROMPT}")),
        (s, plan) => s.or(plan.then(|| PLAN_PROMPT.to_string())),
    };
    let job = ChatJob {
        client,
        db: state.db.clone(),
        opts,
        thread_id: thread_id.clone(),
        run_id: run_id.clone(),
        cancel,
        tools,
        system_prompt,
    };
    let rid = run_id.clone();
    let after = graph_folder.zip(user_message_id).filter(|_| supports_tools && !turn.plan);
    tauri::async_runtime::spawn(async move {
        let db = job.db.clone();
        let tid = job.thread_id.clone();
        runtime::execute(job, sink).await;
        let state = app.state::<AppState>();
        state.finish_run(&rid);
        // Files changed by this reply: bring the code graph up to date.
        if let Some((folder, user_id)) = after {
            if runtime::reply_changed_files(&db, &tid, &user_id).await {
                state.codegraph.sync_after_changes(&folder).await;
            }
        }
    });
    Ok(SendResult { run_id, thread_id })
}

/// Desktop notifications for one run, shown only while the window is not
/// focused: the reply is ready or failed, or a tool needs approval.
struct Notifier {
    app: AppHandle,
    title: String,
    /// Text of the current step, for the notification body.
    text: std::sync::Mutex<String>,
}

impl Notifier {
    fn new(app: AppHandle, title: String) -> Self {
        Notifier { app, title, text: std::sync::Mutex::new(String::new()) }
    }

    fn focused(&self) -> bool {
        self.app.get_webview_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(true)
    }

    fn show(&self, title: &str, body: &str) {
        use tauri_plugin_notification::NotificationExt;
        if self.focused() {
            return;
        }
        let body: String = body.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(180).collect();
        let _ = self.app.notification().builder().title(title).body(body).show();
    }

    fn observe(&self, ev: &UiEvent) {
        use crate::events::{AppEvent, RunStop};
        use sarvam_sdk::StreamEvent;
        match ev {
            UiEvent::Stream(StreamEvent::TextDelta(t)) => {
                let mut s = self.text.lock().unwrap_or_else(|p| p.into_inner());
                if s.len() < 2_000 {
                    s.push_str(t);
                }
            }
            UiEvent::Stream(StreamEvent::ToolCallStart { .. }) => self.text.lock().unwrap_or_else(|p| p.into_inner()).clear(),
            UiEvent::App(AppEvent::ToolApprovalRequired { reason, args, name, .. }) => {
                let what = args
                    .get("command")
                    .and_then(|v| v.as_str())
                    .or_else(|| args.get("path").and_then(|v| v.as_str()))
                    .unwrap_or(name);
                let body = match reason {
                    Some(r) => format!("{r}: {what}"),
                    None => format!("Allow {name}?"),
                };
                self.show("Sarvam needs your approval", &body);
            }
            UiEvent::App(AppEvent::RunFinished { stop, .. }) => {
                let text = self.text.lock().unwrap_or_else(|p| p.into_inner()).clone();
                match stop {
                    RunStop::Finished | RunStop::MaxIterations => {
                        let body = if text.trim().is_empty() { self.title.clone() } else { text };
                        self.show(&format!("Reply ready · {}", self.title), &body);
                    }
                    RunStop::Failed => self.show("Reply failed", &self.title),
                    RunStop::Cancelled => {}
                }
            }
            _ => {}
        }
    }
}

/// Folders for a chat's commands: its scratch folder, and the project folder
/// (or the scratch folder) as the default.
fn workspace(
    app: &AppHandle,
    state: &AppState,
    thread_id: &str,
    project: Option<&repo::ProjectRow>,
) -> CmdResult<crate::shell::Workspace> {
    let scratch = state.home.work().join(thread_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>());
    std::fs::create_dir_all(&scratch).map_err(|e| CmdError::internal(format!("can't create {}: {e}", scratch.display())))?;
    let cwd = project
        .and_then(|p| p.folder.as_ref())
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| scratch.clone());
    let home = app.path().home_dir().unwrap_or_else(|_| scratch.clone());
    Ok(crate::shell::Workspace { scratch, cwd, home, app_data: state.home.root().to_path_buf() })
}

/// Cancel a run. Returns false if the run already ended.
#[tauri::command]
pub fn stop_stream(state: State<'_, AppState>, run_id: String) -> bool {
    state.cancel_run(&run_id)
}

/// Answer a `toolApprovalRequired` prompt. Returns false if it already
/// timed out or the run ended.
#[tauri::command]
pub fn approve_tool_call(state: State<'_, AppState>, approval_id: String, allow: bool) -> bool {
    state.approvals.resolve(&approval_id, allow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_parsing() {
        assert_eq!(parse_reasoning(None).unwrap(), ReasoningSetting::Default);
        assert_eq!(parse_reasoning(Some("off")).unwrap(), ReasoningSetting::Off);
        assert!(parse_reasoning(Some("extreme")).is_err());
        let t = parse_turn(None, Some("plan"), Some("supervised")).unwrap();
        assert!(t.plan && t.approval == Some(Approval::Supervised));
        assert!(!parse_turn(None, None, None).unwrap().plan);
        assert!(parse_turn(None, Some("act"), None).is_err() && parse_turn(None, None, Some("yolo")).is_err());
    }
}
