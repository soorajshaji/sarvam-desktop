//! User approval for tool calls. Lives in the Tauri layer: the SDK only
//! sees a `Tool` that may return `ToolError::Denied`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use sarvam_sdk::{Tool, ToolError};
use serde_json::Value;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::events::{AppEvent, UiEvent};
use crate::runtime::EventSink;

pub const APPROVAL_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Pending approvals across all runs, keyed by approval id.
#[derive(Default)]
pub struct Approvals {
    pending: Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

impl Approvals {
    fn register(&self, id: &str) -> oneshot::Receiver<bool> {
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap_or_else(|p| p.into_inner()).insert(id.to_string(), tx);
        rx
    }

    fn remove(&self, id: &str) {
        self.pending.lock().unwrap_or_else(|p| p.into_inner()).remove(id);
    }

    /// Deliver the user's decision. Returns false if nothing was waiting.
    pub fn resolve(&self, id: &str, allow: bool) -> bool {
        match self.pending.lock().unwrap_or_else(|p| p.into_inner()).remove(id) {
            Some(tx) => tx.send(allow).is_ok(),
            None => false,
        }
    }

    pub fn pending_count(&self) -> usize {
        self.pending.lock().unwrap_or_else(|p| p.into_inner()).len()
    }
}

/// Removes the pending entry even if the waiting future is dropped (the run
/// was cancelled while the prompt was showing).
struct PendingGuard<'a> {
    approvals: &'a Approvals,
    id: String,
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        self.approvals.remove(&self.id);
    }
}

/// Wraps a tool so every call asks the user first, unless auto-approved.
pub struct ApprovalGate {
    pub inner: Arc<dyn Tool>,
    pub server: String,
    pub tool_name: String,
    pub auto_approve: bool,
    pub sink: EventSink,
    pub approvals: Arc<Approvals>,
    pub cancel: CancellationToken,
    pub timeout: Duration,
}

#[async_trait]
impl Tool for ApprovalGate {
    fn name(&self) -> &str {
        self.inner.name()
    }
    fn description(&self) -> &str {
        self.inner.description()
    }
    fn parameters_schema(&self) -> Value {
        self.inner.parameters_schema()
    }
    async fn execute(&self, args: Value) -> Result<String, ToolError> {
        self.execute_call("", args).await
    }

    async fn execute_call(&self, call_id: &str, args: Value) -> Result<String, ToolError> {
        if self.auto_approve {
            return self.inner.execute(args).await;
        }
        let req = ApprovalRequest {
            call_id,
            name: self.inner.name(),
            server: &self.server,
            tool: &self.tool_name,
            args: &args,
            reason: None,
        };
        if !request_approval(&self.approvals, &self.sink, &self.cancel, self.timeout, req).await {
            return Err(ToolError::Denied);
        }
        self.inner.execute(args).await
    }
}

/// What the approval prompt shows.
pub struct ApprovalRequest<'a> {
    pub call_id: &'a str,
    pub name: &'a str,
    pub server: &'a str,
    pub tool: &'a str,
    pub args: &'a Value,
    pub reason: Option<String>,
}

/// Show an Allow/Deny prompt and wait. Cancelling the run or timing out
/// counts as Deny.
pub async fn request_approval(
    approvals: &Approvals,
    sink: &EventSink,
    cancel: &CancellationToken,
    timeout: Duration,
    req: ApprovalRequest<'_>,
) -> bool {
    let approval_id = uuid::Uuid::new_v4().to_string();
    let rx = approvals.register(&approval_id);
    let _guard = PendingGuard { approvals, id: approval_id.clone() };
    sink(UiEvent::App(AppEvent::ToolApprovalRequired {
        approval_id: approval_id.clone(),
        call_id: req.call_id.to_string(),
        name: req.name.to_string(),
        server: req.server.to_string(),
        tool: req.tool.to_string(),
        args: req.args.clone(),
        reason: req.reason,
    }));
    let allowed = tokio::select! {
        biased;
        _ = cancel.cancelled() => false,
        r = rx => r.unwrap_or(false),
        _ = tokio::time::sleep(timeout) => false,
    };
    sink(UiEvent::App(AppEvent::ToolApprovalResolved { approval_id, call_id: req.call_id.to_string(), allowed }));
    allowed
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo;
    #[async_trait]
    impl Tool for Echo {
        fn name(&self) -> &str {
            "srv__echo"
        }
        fn description(&self) -> &str {
            "echo"
        }
        fn parameters_schema(&self) -> Value {
            serde_json::json!({"type": "object"})
        }
        async fn execute(&self, args: Value) -> Result<String, ToolError> {
            Ok(args["text"].as_str().unwrap_or_default().to_string())
        }
    }

    struct Harness {
        gate: Arc<ApprovalGate>,
        approvals: Arc<Approvals>,
        events: Arc<Mutex<Vec<UiEvent>>>,
        cancel: CancellationToken,
    }

    fn harness(auto: bool, timeout: Duration, decide: Option<bool>) -> Harness {
        let approvals = Arc::new(Approvals::default());
        let events = Arc::new(Mutex::new(Vec::new()));
        let (ev, ap) = (events.clone(), approvals.clone());
        // Optionally answer the prompt as soon as it is shown, like a user.
        let sink: EventSink = Arc::new(move |e: UiEvent| {
            if let (Some(allow), UiEvent::App(AppEvent::ToolApprovalRequired { approval_id, .. })) = (decide, &e) {
                let (ap, id) = (ap.clone(), approval_id.clone());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    ap.resolve(&id, allow);
                });
            }
            ev.lock().unwrap().push(e);
        });
        let cancel = CancellationToken::new();
        let gate = Arc::new(ApprovalGate {
            inner: Arc::new(Echo),
            server: "srv".into(),
            tool_name: "echo".into(),
            auto_approve: auto,
            sink,
            approvals: approvals.clone(),
            cancel: cancel.clone(),
            timeout,
        });
        Harness { gate, approvals, events, cancel }
    }

    fn args() -> Value {
        serde_json::json!({"text": "hi"})
    }

    #[tokio::test]
    async fn auto_approved_runs_without_prompt() {
        let h = harness(true, APPROVAL_TIMEOUT, None);
        assert_eq!(h.gate.execute_call("c1", args()).await.unwrap(), "hi");
        assert!(h.events.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn allowed_runs_and_reports_ids() {
        let h = harness(false, APPROVAL_TIMEOUT, Some(true));
        assert_eq!(h.gate.execute_call("c1", args()).await.unwrap(), "hi");
        let ev = h.events.lock().unwrap();
        assert_eq!(ev.len(), 2);
        match &ev[0] {
            UiEvent::App(AppEvent::ToolApprovalRequired { call_id, name, server, tool, .. }) => {
                assert_eq!((call_id.as_str(), name.as_str(), server.as_str(), tool.as_str()), ("c1", "srv__echo", "srv", "echo"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&ev[1], UiEvent::App(AppEvent::ToolApprovalResolved { allowed: true, .. })));
        assert_eq!(h.approvals.pending_count(), 0);
    }

    #[tokio::test]
    async fn denied_returns_denied() {
        let h = harness(false, APPROVAL_TIMEOUT, Some(false));
        assert_eq!(h.gate.execute_call("c1", args()).await, Err(ToolError::Denied));
        assert_eq!(ToolError::Denied.to_string(), "denied by user");
        assert!(matches!(&h.events.lock().unwrap()[1], UiEvent::App(AppEvent::ToolApprovalResolved { allowed: false, .. })));
    }

    #[tokio::test]
    async fn cancelled_while_waiting_is_denied_and_cleaned_up() {
        let h = harness(false, APPROVAL_TIMEOUT, None);
        let cancel = h.cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            cancel.cancel();
        });
        assert_eq!(h.gate.execute_call("c1", args()).await, Err(ToolError::Denied));
        assert_eq!(h.approvals.pending_count(), 0);
    }

    #[tokio::test]
    async fn timeout_is_denied() {
        let h = harness(false, Duration::from_millis(30), None);
        assert_eq!(h.gate.execute_call("c1", args()).await, Err(ToolError::Denied));
    }

    #[tokio::test]
    async fn dropped_future_removes_pending_entry() {
        let h = harness(false, APPROVAL_TIMEOUT, None);
        let fut = h.gate.execute_call("c1", args());
        let _ = tokio::time::timeout(Duration::from_millis(20), fut).await;
        assert_eq!(h.approvals.pending_count(), 0);
        assert!(!h.approvals.resolve("anything", true));
    }
}
