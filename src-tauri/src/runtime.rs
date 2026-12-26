//! Chat run orchestration, independent of Tauri so it can be tested:
//! prepare the thread, load history, run the agent, persist, report.

use std::sync::Arc;

use sarvam_sdk::{Agent, Message, RunOptions, RunOutcome, SarvamClient, StopReason, ToolRegistry};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::events::{AppEvent, RunStop, UiEvent};
use crate::mcp::adapter;
use crate::mcp::approval::APPROVAL_TIMEOUT;
use crate::mcp::{ApprovalGate, Approvals, ConnectedTool};
use crate::storage::repo::{self, Attachment, MessageStatus, NewMessage};
use crate::storage::{Db, DbError};

/// Where run events go (the per-request Channel in the app).
pub type EventSink = Arc<dyn Fn(UiEvent) + Send + Sync>;

/// Agent tools for one run: every connected MCP tool behind an approval
/// gate that reports to this run's sink.
pub fn mcp_registry(
    connected: &[ConnectedTool],
    sink: &EventSink,
    approvals: &Arc<Approvals>,
    cancel: &CancellationToken,
) -> ToolRegistry {
    let mut reg = ToolRegistry::new();
    for (tool, auto_approve) in adapter::build_tools(connected) {
        let server = tool.server.clone();
        let tool_name = tool.tool_name.clone();
        reg.register(Arc::new(ApprovalGate {
            inner: Arc::new(tool),
            server,
            tool_name,
            auto_approve,
            sink: sink.clone(),
            approvals: approvals.clone(),
            cancel: cancel.clone(),
            timeout: APPROVAL_TIMEOUT,
        }));
    }
    reg
}

/// A user message to store before a run.
#[derive(Debug, Clone, Default)]
pub struct PreparedMessage {
    /// `None` starts a new thread.
    pub thread_id: Option<String>,
    /// Project for a new thread (ignored for existing threads).
    pub project_id: Option<String>,
    pub prompt: String,
    pub model: String,
    /// Replace this user message (and everything after it) with the new one.
    pub edit_message_id: Option<String>,
    pub attachments: Vec<Attachment>,
}

/// Create the thread if needed, store the user message and record the model.
/// Returns the thread id.
pub async fn prepare_thread(db: &Db, thread_id: Option<String>, prompt: String, model: String) -> Result<String, DbError> {
    prepare_message(db, PreparedMessage { thread_id, prompt, model, ..Default::default() }).await
}

pub async fn prepare_message(db: &Db, p: PreparedMessage) -> Result<String, DbError> {
    db.call(move |c| {
        let PreparedMessage { thread_id, project_id, prompt, model, edit_message_id, mut attachments } = p;
        let id = match thread_id {
            Some(id) => {
                if repo::get_thread(c, &id)?.is_none() {
                    return Err(DbError::NotFound(format!("thread {id} not found")));
                }
                if let Some(mid) = &edit_message_id {
                    let kept = repo::truncate_for_edit(c, &id, mid)?;
                    if attachments.is_empty() {
                        attachments = kept;
                    }
                }
                repo::touch_thread(c, &id, &model)?;
                id
            }
            None => {
                let title = match attachments.first() {
                    Some(a) if prompt.trim().is_empty() => repo::title_from_prompt(&a.name),
                    _ => repo::title_from_prompt(&prompt),
                };
                repo::create_thread(c, &title, &model, project_id.as_deref())?.id
            }
        };
        let mut msg = NewMessage::complete(Message::user(prompt));
        msg.attachments = attachments;
        repo::append_messages(c, &id, &[msg])?;
        Ok(id)
    })
    .await
}

/// Drop the last reply so it can be generated again, and record the model.
pub async fn prepare_regenerate(db: &Db, thread_id: String, model: String) -> Result<(), DbError> {
    db.call(move |c| {
        if repo::get_thread(c, &thread_id)?.is_none() {
            return Err(DbError::NotFound(format!("thread {thread_id} not found")));
        }
        repo::truncate_for_regenerate(c, &thread_id)?;
        repo::touch_thread(c, &thread_id, &model)
    })
    .await
}

pub struct ChatJob {
    pub client: SarvamClient,
    pub db: Db,
    pub opts: RunOptions,
    pub thread_id: String,
    pub run_id: String,
    pub cancel: CancellationToken,
    pub tools: ToolRegistry,
    /// Prepended to the history (profile, instructions, skills catalogue).
    pub system_prompt: Option<String>,
}

/// Map a run's messages to rows: the trailing partial assistant message of a
/// cancelled/failed run is marked; a failed run with no partial text gets an
/// error marker row so the failure shows after reload.
pub fn messages_to_persist(outcome: &RunOutcome) -> Vec<NewMessage> {
    let mut rows: Vec<NewMessage> = outcome.new_messages.iter().cloned().map(NewMessage::complete).collect();
    let partial_status = match &outcome.stop {
        StopReason::Cancelled => Some(MessageStatus::Cancelled),
        StopReason::Failed(_) => Some(MessageStatus::Error),
        _ => None,
    };
    if let Some(status) = partial_status {
        let trailing_partial =
            matches!(rows.last(), Some(NewMessage { message: Message::Assistant { tool_calls: None, .. }, .. }));
        if trailing_partial {
            rows.last_mut().unwrap().status = status;
        } else if let StopReason::Failed(e) = &outcome.stop {
            rows.push(NewMessage::with_status(Message::assistant(format!("Error: {e}")), status));
        }
    }
    rows
}

/// Whether the reply to `user_message_id` changed files (`write_file`/`edit_file`).
pub async fn reply_changed_files(db: &Db, thread_id: &str, user_message_id: &str) -> bool {
    let (t, u) = (thread_id.to_string(), user_message_id.to_string());
    db.call(move |c| Ok(crate::shell::changes::list(c, &t)?.iter().any(|f| f.user_message_id == u && !f.undone)))
        .await
        .unwrap_or(false)
}

/// Run a prepared job to completion. Always ends with `RunFinished`.
pub async fn execute(job: ChatJob, sink: EventSink) -> RunStop {
    let ChatJob { client, db, opts, thread_id, run_id, cancel, tools, system_prompt } = job;
    let tid = thread_id.clone();
    let history = match db.call(move |c| repo::get_messages(c, &tid)).await {
        Ok(rows) => {
            let mut h = repo::history_for_api(&rows);
            if let Some(sp) = system_prompt {
                h.insert(0, Message::system(sp));
            }
            h
        }
        Err(e) => {
            sink(UiEvent::Stream(sarvam_sdk::StreamEvent::Error { kind: sarvam_sdk::ErrorKind::Config, message: e.to_string() }));
            sink(UiEvent::App(AppEvent::RunFinished { run_id, thread_id: Some(thread_id), stop: RunStop::Failed }));
            return RunStop::Failed;
        }
    };

    let (tx, mut rx) = mpsc::channel(256);
    let fwd_sink = sink.clone();
    let forward = tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            fwd_sink(UiEvent::Stream(ev));
        }
    });
    let outcome = Agent::run(&client, &opts, history, &tools, cancel, tx).await;
    let _ = forward.await;

    let rows = messages_to_persist(&outcome);
    let tid = thread_id.clone();
    if !rows.is_empty() {
        if let Err(e) = db.call(move |c| repo::append_messages(c, &tid, &rows).map(|_| ())).await {
            // Most likely the thread was deleted mid-run.
            eprintln!("sarvam-desktop: failed to persist run {run_id}: {e}");
        }
    }
    let stop = RunStop::from(&outcome.stop);
    sink(UiEvent::App(AppEvent::RunFinished { run_id, thread_id: Some(thread_id), stop }));
    stop
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use sarvam_sdk::{ReasoningSetting, StreamEvent};

    async fn setup() -> (sarvam_mock::MockServer, SarvamClient, Db) {
        let mock = sarvam_mock::MockServer::start(sarvam_mock::MockConfig { latency_ms: 0 }).await;
        let client = SarvamClient::builder().api_key("dev").base_url(&mock.base_url).build().unwrap();
        (mock, client, Db::open_in_memory().unwrap())
    }

    fn collecting_sink() -> (EventSink, Arc<Mutex<Vec<UiEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let e2 = events.clone();
        (Arc::new(move |e| e2.lock().unwrap().push(e)), events)
    }

    fn job(client: &SarvamClient, db: &Db, thread_id: &str) -> ChatJob {
        let mut opts = RunOptions::new("sarvam-105b", 1024);
        opts.reasoning = ReasoningSetting::Off;
        ChatJob {
            client: client.clone(),
            db: db.clone(),
            opts,
            thread_id: thread_id.into(),
            run_id: "run1".into(),
            cancel: CancellationToken::new(),
            tools: ToolRegistry::new(),
            system_prompt: None,
        }
    }

    #[tokio::test]
    async fn system_prompt_is_sent_first_but_not_stored() {
        let (mock, client, db) = setup().await;
        let tid = prepare_thread(&db, None, "hi".into(), "sarvam-105b".into()).await.unwrap();
        let mut j = job(&client, &db, &tid);
        j.system_prompt = Some("Call the user Sooraj.".into());
        let (sink, _) = collecting_sink();
        execute(j, sink).await;
        let msgs = mock.chat_requests()[0]["messages"].as_array().unwrap().clone();
        assert_eq!(msgs[0]["role"], "system");
        assert_eq!(msgs[0]["content"], "Call the user Sooraj.");
        let rows = db.with(|c| repo::get_messages(c, &tid)).unwrap();
        assert!(rows.iter().all(|r| r.role != "system"));
    }

    /// The code graph section rides in the system prompt: sent, never stored.
    #[tokio::test]
    async fn code_graph_context_is_sent_but_not_stored() {
        let (mock, client, db) = setup().await;
        let tid = prepare_thread(&db, None, "fix login".into(), "sarvam-105b".into()).await.unwrap();
        let mut j = job(&client, &db, &tid);
        let graph = crate::codegraph::prompt(&crate::codegraph::Status::Ready, Some("codegraph_explore"), Some("## Code Context\nfn login()"));
        j.system_prompt = Some(format!("base\n\n{graph}"));
        let (sink, _) = collecting_sink();
        execute(j, sink).await;
        let sys = mock.chat_requests()[0]["messages"][0].clone();
        assert_eq!(sys["role"], "system");
        let text = sys["content"].as_str().unwrap();
        assert!(text.contains("call `codegraph_explore`") && text.contains("fn login()"));
        let rows = db.with(|c| repo::get_messages(c, &tid)).unwrap();
        assert!(rows.iter().all(|r| !r.content.as_deref().unwrap_or("").contains("fn login()")));
    }

    #[tokio::test]
    async fn reply_changed_files_checks_this_reply_only() {
        let (_m, _c, db) = setup().await;
        let tid = prepare_thread(&db, None, "edit".into(), "m".into()).await.unwrap();
        let uid = db.with(|c| repo::get_messages(c, &tid)).unwrap()[0].id.clone();
        assert!(!reply_changed_files(&db, &tid, &uid).await);
        let dir = tempfile::tempdir().unwrap();
        let log = crate::shell::changes::ChangeLog { db: db.clone(), thread_id: tid.clone(), user_message_id: uid.clone(), backups: dir.path().join("b") };
        let f = dir.path().join("a.txt");
        let before = log.before(&f).unwrap();
        std::fs::write(&f, "x").unwrap();
        log.record(&f, before, b"x").await.unwrap();
        assert!(reply_changed_files(&db, &tid, &uid).await);
        assert!(!reply_changed_files(&db, &tid, "other").await);
    }

    #[tokio::test]
    async fn persists_a_conversation_and_sends_full_history() {
        let (mock, client, db) = setup().await;
        let tid = prepare_thread(&db, None, "first question".into(), "sarvam-105b".into()).await.unwrap();
        let (sink, events) = collecting_sink();
        assert_eq!(execute(job(&client, &db, &tid), sink).await, RunStop::Finished);

        let rows = db.with(|c| repo::get_messages(c, &tid)).unwrap();
        assert_eq!(rows.iter().map(|r| r.role.as_str()).collect::<Vec<_>>(), vec!["user", "assistant"]);
        let thread = db.with(|c| repo::get_thread(c, &tid)).unwrap().unwrap();
        assert_eq!(thread.title, "first question");
        let last = events.lock().unwrap().last().cloned().unwrap();
        assert!(matches!(last, UiEvent::App(AppEvent::RunFinished { stop: RunStop::Finished, thread_id: Some(ref t), .. }) if t == &tid));

        // Second turn in the same thread sends the earlier messages too.
        prepare_thread(&db, Some(tid.clone()), "second".into(), "gemma4".into()).await.unwrap();
        let (sink, _) = collecting_sink();
        execute(job(&client, &db, &tid), sink).await;
        let reqs = mock.chat_requests();
        let msgs = reqs[1]["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[2]["content"], "second");
        assert_eq!(db.with(|c| repo::get_thread(c, &tid)).unwrap().unwrap().model, "gemma4");
        assert_eq!(db.with(|c| repo::get_messages(c, &tid)).unwrap().len(), 4);
    }

    /// End to end: the mock model asks for `mcp-echo__echo`, the gate asks
    /// for approval, the "user" allows it, mcp-echo runs, and the result
    /// lands in the persisted messages.
    #[tokio::test]
    async fn mcp_tool_round_trip_with_approval() {
        use crate::mcp::McpManager;

        let exe = crate::mcp::manager::mcp_echo_path();
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("mcp.json");
        std::fs::write(
            &cfg,
            serde_json::json!({"mcpServers": {"mcp-echo": {"command": exe.to_string_lossy(), "autoApprove": ["add"]}}})
                .to_string(),
        )
        .unwrap();
        let mcp = McpManager::new(cfg);
        mcp.reload().await;
        let connected = mcp.connected_tools();
        assert_eq!(connected.len(), 2);

        let (_mock, client, db) = setup().await;
        let tid = prepare_thread(&db, None, "use tool echo hello from mcp".into(), "sarvam-105b".into()).await.unwrap();
        let approvals = Arc::new(Approvals::default());
        let events = Arc::new(Mutex::new(Vec::new()));
        let (ev, ap) = (events.clone(), approvals.clone());
        let sink: EventSink = Arc::new(move |e: UiEvent| {
            if let UiEvent::App(AppEvent::ToolApprovalRequired { approval_id, .. }) = &e {
                let (ap, id) = (ap.clone(), approval_id.clone());
                tokio::spawn(async move { ap.resolve(&id, true) });
            }
            ev.lock().unwrap().push(e);
        });
        let mut j = job(&client, &db, &tid);
        j.tools = mcp_registry(&connected, &sink, &approvals, &j.cancel);
        let mut names: Vec<_> = j.tools.names().map(str::to_string).collect();
        names.sort();
        assert_eq!(names, vec!["mcp-echo__add", "mcp-echo__echo"]);

        assert_eq!(execute(j, sink).await, RunStop::Finished);

        let rows = db.with(|c| repo::get_messages(c, &tid)).unwrap();
        let roles: Vec<_> = rows.iter().map(|r| r.role.as_str()).collect();
        assert_eq!(roles, vec!["user", "assistant", "tool", "assistant"]);
        assert_eq!(rows[1].tool_calls.as_ref().unwrap()[0].function.name, "mcp-echo__echo");
        assert_eq!(rows[2].content.as_deref(), Some("hello from mcp"));
        assert!(rows[3].content.as_deref().unwrap().contains("hello from mcp"));

        let ev = events.lock().unwrap().clone();
        let call_id = rows[1].tool_calls.as_ref().unwrap()[0].id.clone();
        assert!(ev.iter().any(|e| matches!(e, UiEvent::App(AppEvent::ToolApprovalRequired { call_id: c, .. }) if c == &call_id)));
        assert!(ev.iter().any(|e| matches!(e, UiEvent::App(AppEvent::ToolApprovalResolved { allowed: true, .. }))));
        assert!(ev.iter().any(|e| matches!(e, UiEvent::Stream(StreamEvent::ToolCallResult { is_error: false, output, .. }) if output == "hello from mcp")));
        mcp.shutdown().await;
    }

    #[tokio::test]
    async fn regenerate_replaces_the_last_reply_and_edit_rewrites_history() {
        let (mock, client, db) = setup().await;
        let tid = prepare_thread(&db, None, "first".into(), "sarvam-105b".into()).await.unwrap();
        let (sink, _) = collecting_sink();
        execute(job(&client, &db, &tid), sink).await;
        prepare_thread(&db, Some(tid.clone()), "second".into(), "sarvam-105b".into()).await.unwrap();
        let (sink, _) = collecting_sink();
        execute(job(&client, &db, &tid), sink).await;
        assert_eq!(db.with(|c| repo::get_messages(c, &tid)).unwrap().len(), 4);

        // Regenerate with another model: same user turns, one new reply.
        prepare_regenerate(&db, tid.clone(), "gemma4".into()).await.unwrap();
        let (sink, _) = collecting_sink();
        execute(job(&client, &db, &tid), sink).await;
        let rows = db.with(|c| repo::get_messages(c, &tid)).unwrap();
        assert_eq!(rows.iter().map(|r| r.role.as_str()).collect::<Vec<_>>(), vec!["user", "assistant", "user", "assistant"]);
        assert_eq!(db.with(|c| repo::get_thread(c, &tid)).unwrap().unwrap().model, "gemma4");
        let last_req = mock.chat_requests().last().unwrap()["messages"].as_array().unwrap().clone();
        assert_eq!(last_req.len(), 3, "old reply is not sent back");

        // Edit the first message: everything after it goes.
        let first_id = rows[0].id.clone();
        let p = PreparedMessage {
            thread_id: Some(tid.clone()),
            prompt: "first, edited".into(),
            model: "sarvam-105b".into(),
            edit_message_id: Some(first_id),
            ..Default::default()
        };
        prepare_message(&db, p).await.unwrap();
        let rows = db.with(|c| repo::get_messages(c, &tid)).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].content.as_deref(), Some("first, edited"));
    }

    #[tokio::test]
    async fn new_thread_in_project_and_file_only_message() {
        let (_m, _c, db) = setup().await;
        let project = db
            .with(|c| {
                repo::create_project(
                    c,
                    repo::ProjectPatch { name: "P".into(), instructions: String::new(), default_model: None, connectors: None, folder: None, auto_run_commands: false },
                )
            })
            .unwrap();
        let a = Attachment {
            id: "x".into(),
            name: "report.pdf".into(),
            kind: "pdf".into(),
            size: 3,
            chars: 3,
            truncated: false,
            path: None,
            text: "abc".into(),
        };
        let p = PreparedMessage {
            project_id: Some(project.id.clone()),
            prompt: String::new(),
            model: "m".into(),
            attachments: vec![a],
            ..Default::default()
        };
        let tid = prepare_message(&db, p).await.unwrap();
        let t = db.with(|c| repo::get_thread(c, &tid)).unwrap().unwrap();
        assert_eq!(t.project_id.as_deref(), Some(project.id.as_str()));
        assert_eq!(t.title, "report.pdf");
    }

    #[tokio::test]
    async fn unknown_thread_is_rejected() {
        let (_m, _c, db) = setup().await;
        assert!(matches!(
            prepare_thread(&db, Some("nope".into()), "x".into(), "m".into()).await,
            Err(DbError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn failed_run_saves_error_marker_excluded_from_history() {
        let (mock, client, db) = setup().await;
        let tid = prepare_thread(&db, None, "!quota".into(), "sarvam-105b".into()).await.unwrap();
        let (sink, events) = collecting_sink();
        assert_eq!(execute(job(&client, &db, &tid), sink).await, RunStop::Failed);
        let rows = db.with(|c| repo::get_messages(c, &tid)).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].status, MessageStatus::Error);
        assert!(rows[1].content.as_deref().unwrap().contains("quota"));
        assert!(events.lock().unwrap().iter().any(|e| matches!(e, UiEvent::Stream(StreamEvent::Error { .. }))));

        prepare_thread(&db, Some(tid.clone()), "hello".into(), "sarvam-105b".into()).await.unwrap();
        let (sink, _) = collecting_sink();
        execute(job(&client, &db, &tid), sink).await;
        let reqs = mock.chat_requests();
        let roles: Vec<_> =
            reqs.last().unwrap()["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap().to_string()).collect();
        assert_eq!(roles, vec!["user", "user"], "error row is not sent");
    }

    #[tokio::test]
    async fn cancelled_run_saves_partial_as_cancelled() {
        let mock = sarvam_mock::MockServer::start(sarvam_mock::MockConfig { latency_ms: 10 }).await;
        let client = SarvamClient::builder().api_key("dev").base_url(&mock.base_url).build().unwrap();
        let db = Db::open_in_memory().unwrap();
        let tid = prepare_thread(&db, None, "!long".into(), "sarvam-105b".into()).await.unwrap();
        let j = job(&client, &db, &tid);
        let cancel = j.cancel.clone();
        let count = Arc::new(Mutex::new(0usize));
        let c2 = count.clone();
        let sink: EventSink = Arc::new(move |e| {
            if matches!(e, UiEvent::Stream(StreamEvent::TextDelta(_))) {
                let mut n = c2.lock().unwrap();
                *n += 1;
                if *n == 4 {
                    cancel.cancel();
                }
            }
        });
        assert_eq!(execute(j, sink).await, RunStop::Cancelled);
        let rows = db.with(|c| repo::get_messages(c, &tid)).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].status, MessageStatus::Cancelled);
        assert!(rows[1].content.as_deref().unwrap().starts_with("1. Monsoon"));
        let h = repo::history_for_api(&rows);
        assert_eq!(h.len(), 2, "cancelled partial text is kept as plain assistant content");
    }
}
