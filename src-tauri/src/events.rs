//! Events sent to the UI over a per-request `tauri::ipc::Channel`.

use sarvam_sdk::StreamEvent;
use serde::Serialize;

/// Everything the UI can receive for one run. SDK events pass through
/// unchanged; app events use the same `{type, payload}` shape.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum UiEvent {
    Stream(StreamEvent),
    App(AppEvent),
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AppEvent {
    /// Sent after the run ended and its messages were persisted. The UI
    /// reloads the thread on this event.
    RunFinished { run_id: String, thread_id: Option<String>, stop: RunStop },
    /// A tool call is waiting for Allow/Deny. `call_id` matches
    /// `toolCallStart.id`; `name` is the exposed name, `tool` the server's.
    ToolApprovalRequired {
        approval_id: String,
        call_id: String,
        name: String,
        server: String,
        tool: String,
        args: serde_json::Value,
        /// Why approval is needed (built-in tools), e.g. "Deletes files".
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// The prompt was answered, cancelled or timed out.
    ToolApprovalResolved { approval_id: String, call_id: String, allowed: bool },
    /// Live output from a running command (stdout and stderr, as produced).
    ToolOutput { call_id: String, chunk: String },
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RunStop {
    Finished,
    Cancelled,
    MaxIterations,
    Failed,
}

impl From<&sarvam_sdk::StopReason> for RunStop {
    fn from(s: &sarvam_sdk::StopReason) -> Self {
        match s {
            sarvam_sdk::StopReason::Finished => RunStop::Finished,
            sarvam_sdk::StopReason::Cancelled => RunStop::Cancelled,
            sarvam_sdk::StopReason::MaxIterations => RunStop::MaxIterations,
            sarvam_sdk::StopReason::Failed(_) => RunStop::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wire_shapes_match_ipc_ts() {
        let e = UiEvent::Stream(StreamEvent::TextDelta("hi".into()));
        assert_eq!(serde_json::to_value(e).unwrap(), json!({"type": "textDelta", "payload": "hi"}));
        let e = UiEvent::App(AppEvent::RunFinished { run_id: "r".into(), thread_id: None, stop: RunStop::MaxIterations });
        assert_eq!(
            serde_json::to_value(e).unwrap(),
            json!({"type": "runFinished", "payload": {"runId": "r", "threadId": null, "stop": "maxIterations"}})
        );
    }
}
