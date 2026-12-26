import { useCallback, useReducer, useRef } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { toCmdError, type CmdError, type RunStop, type SendResult, type UiEvent, type Usage } from "../types/ipc";
import { pushText, type ReplyPart, type ToolView, type TranscriptItem } from "../lib/transcript";

export type ToolCallView = ToolView;

export type StreamStatus = "idle" | "streaming" | "finished" | "cancelled" | "error";

export interface ChatStreamState {
  status: StreamStatus;
  runId: string | null;
  threadId: string | null;
  thinking: string;
  text: string;
  tools: ToolCallView[];
  error: CmdError | null;
  usage: Usage | null;
  finishReason: string | null;
  stop: RunStop | null;
  stopRequested: boolean;
  /** Set when a tool result arrived, so the next text starts a new paragraph. */
  afterTools: boolean;
  /** Text and tools in the order they arrived. */
  parts: ReplyPart[];
}

export const initialStreamState: ChatStreamState = {
  status: "idle",
  runId: null,
  threadId: null,
  thinking: "",
  text: "",
  tools: [],
  error: null,
  usage: null,
  finishReason: null,
  stop: null,
  stopRequested: false,
  afterTools: false,
  parts: [],
};

/** Add a tool to the display order once. */
const withTool = (parts: ReplyPart[], id: string): ReplyPart[] =>
  parts.some((p) => p.kind === "tool" && p.id === id) ? parts : [...parts, { kind: "tool", id }];

export type StreamAction =
  | { type: "start"; threadId?: string | null }
  | { type: "started"; runId: string; threadId?: string | null }
  | { type: "event"; event: UiEvent }
  | { type: "stopRequested" }
  | { type: "failed"; error: CmdError }
  /** The run's messages were reloaded from the DB: drop the live view, keep the error. */
  | { type: "settled" }
  | { type: "clearError" }
  | { type: "reset" };

const isActive = (s: ChatStreamState) => s.status === "streaming";

/** Live command output kept per tool call (the end of it). */
export const LIVE_OUTPUT_CHARS = 64_000;

/** Pure reducer: folds Channel events into the live view of one run. */
export function chatStreamReducer(state: ChatStreamState, action: StreamAction): ChatStreamState {
  switch (action.type) {
    case "start":
      return { ...initialStreamState, status: "streaming", threadId: action.threadId ?? null };
    case "started":
      return { ...state, runId: action.runId, threadId: action.threadId ?? state.threadId };
    case "stopRequested":
      return isActive(state) ? { ...state, stopRequested: true } : state;
    case "failed":
      return { ...state, status: "error", error: action.error };
    case "reset":
      return initialStreamState;
    case "settled":
      return isActive(state) ? state : { ...initialStreamState, error: state.error, threadId: state.threadId };
    case "clearError":
      return { ...state, error: null };
    case "event":
      return applyEvent(state, action.event);
  }
}

function applyEvent(state: ChatStreamState, ev: UiEvent): ChatStreamState {
  switch (ev.type) {
    case "thinkingDelta":
      return { ...state, thinking: state.thinking + ev.payload };
    case "textDelta": {
      const sep = state.afterTools && state.text.length > 0 ? "\n\n" : "";
      return { ...state, text: state.text + sep + ev.payload, afterTools: false, parts: pushText(state.parts, ev.payload) };
    }
    case "toolCallStart": {
      // The approval prompt can arrive before toolCallStart: merge, don't duplicate.
      const existing = state.tools.find((t) => t.id === ev.payload.id);
      if (existing) {
        return {
          ...state,
          tools: state.tools.map((t) => (t.id === ev.payload.id ? { ...t, name: t.name || ev.payload.name, args: ev.payload.args } : t)),
        };
      }
      return {
        ...state,
        tools: [...state.tools, { id: ev.payload.id, name: ev.payload.name, args: ev.payload.args, status: "running" }],
        parts: withTool(state.parts, ev.payload.id),
      };
    }
    case "toolApprovalRequired": {
      const p = ev.payload;
      const update = (t: ToolView): ToolView => ({ ...t, status: "awaitingApproval", approvalId: p.approvalId, server: p.server, reason: p.reason });
      if (state.tools.some((t) => t.id === p.callId)) {
        return { ...state, tools: state.tools.map((t) => (t.id === p.callId ? update(t) : t)) };
      }
      return {
        ...state,
        tools: [...state.tools, update({ id: p.callId, name: p.name, args: p.args, status: "running" })],
        parts: withTool(state.parts, p.callId),
      };
    }
    case "toolApprovalResolved": {
      const p = ev.payload;
      return {
        ...state,
        tools: state.tools.map((t) =>
          t.id === p.callId && t.status === "awaitingApproval"
            ? { ...t, approvalId: undefined, status: p.allowed ? "running" : "error", output: p.allowed ? t.output : "Denied" }
            : t,
        ),
      };
    }
    case "toolOutput": {
      const p = ev.payload;
      return {
        ...state,
        tools: state.tools.map((t) => {
          if (t.id !== p.callId) return t;
          const next = (t.liveOutput ?? "") + p.chunk;
          // Keep the DOM light: only the most recent part is shown live.
          return { ...t, liveOutput: next.length > LIVE_OUTPUT_CHARS ? next.slice(-LIVE_OUTPUT_CHARS) : next };
        }),
      };
    }
    case "toolCallResult":
      return {
        ...state,
        afterTools: true,
        tools: state.tools.map((t) =>
          t.id === ev.payload.id
            ? { ...t, status: ev.payload.isError ? "error" : "success", output: ev.payload.output }
            : t,
        ),
      };
    case "error":
      return { ...state, error: { kind: ev.payload.kind, message: ev.payload.message } };
    case "done":
      return { ...state, usage: ev.payload.usage, finishReason: ev.payload.finishReason };
    case "runFinished": {
      const stop = ev.payload.stop;
      const status: StreamStatus =
        stop === "cancelled" ? "cancelled" : stop === "failed" || state.error ? "error" : "finished";
      return {
        ...state,
        status,
        stop,
        runId: ev.payload.runId,
        threadId: ev.payload.threadId ?? state.threadId,
        tools: state.tools.map((t) => (t.status === "running" ? { ...t, status: "error" } : t)),
      };
    }
    default:
      return state;
  }
}

/** The live run as a transcript item (null when nothing is in flight). */
export function liveItem(state: ChatStreamState): TranscriptItem | null {
  if (state.status === "idle") return null;
  if (!state.text && !state.thinking && state.tools.length === 0 && state.status !== "streaming") return null;
  return {
    kind: "assistant",
    id: `live-${state.runId ?? "pending"}`,
    text: state.text,
    reasoning: state.thinking,
    tools: state.tools,
    parts: state.parts,
    status: state.status === "cancelled" ? "cancelled" : state.status === "error" ? "error" : "complete",
  };
}

export interface SendArgs {
  prompt: string;
  model: string;
  reasoning?: string;
  /** "plan" or "edit". */
  mode?: string;
  /** "supervised", "accept_edits" or "auto". */
  approval?: string;
  threadId?: string | null;
  /** Project for a new chat. */
  projectId?: string | null;
  /** Replace this user message (and everything after it). */
  editMessageId?: string | null;
  /** Ids from `read_dropped_files`. */
  attachmentIds?: string[];
}

export interface RegenerateArgs {
  threadId: string;
  model: string;
  reasoning?: string;
  mode?: string;
  approval?: string;
}

type Invoke = typeof invoke;

/** Hook: one live run at a time, streamed over a per-request Channel. */
export function useChatStream(opts: { invoke?: Invoke; onFinished?: (s: { threadId: string | null; stop: RunStop }) => void } = {}) {
  const [state, dispatch] = useReducer(chatStreamReducer, initialStreamState);
  const call = opts.invoke ?? invoke;
  const runIdRef = useRef<string | null>(null);
  const onFinishedRef = useRef(opts.onFinished);
  onFinishedRef.current = opts.onFinished;

  /** Start a run with `command`; events stream over a fresh Channel. */
  const run = useCallback(
    async (command: "send_message" | "regenerate_reply", threadId: string | null, args: Record<string, unknown>) => {
      dispatch({ type: "start", threadId });
      const channel = new Channel<UiEvent>();
      channel.onmessage = (event) => {
        dispatch({ type: "event", event });
        if (event.type === "runFinished") {
          runIdRef.current = null;
          onFinishedRef.current?.({ threadId: event.payload.threadId, stop: event.payload.stop });
        }
      };
      try {
        const res = await call<SendResult>(command, { ...args, onEvent: channel });
        runIdRef.current = res.runId;
        dispatch({ type: "started", runId: res.runId, threadId: res.threadId });
        return res.threadId;
      } catch (e) {
        dispatch({ type: "failed", error: toCmdError(e) });
        return null;
      }
    },
    [call],
  );

  const send = useCallback(
    ({ prompt, model, reasoning, mode, approval, threadId, projectId, editMessageId, attachmentIds }: SendArgs) =>
      run("send_message", threadId ?? null, {
        prompt,
        model,
        reasoning,
        mode,
        approval,
        threadId: threadId ?? null,
        projectId: threadId ? null : (projectId ?? null),
        editMessageId: editMessageId ?? null,
        attachmentIds: attachmentIds ?? [],
      }),
    [run],
  );

  const regenerate = useCallback(
    ({ threadId, model, reasoning, mode, approval }: RegenerateArgs) =>
      run("regenerate_reply", threadId, { threadId, model, reasoning, mode, approval }),
    [run],
  );

  const stop = useCallback(async () => {
    const runId = runIdRef.current;
    dispatch({ type: "stopRequested" });
    if (runId) {
      await call("stop_stream", { runId }).catch(() => undefined);
    }
  }, [call]);

  /** Answer an approval prompt (Allow/Deny on a tool badge). */
  const decide = useCallback(
    async (approvalId: string, allow: boolean) => {
      // Optimistic: the resolved event confirms it.
      dispatch({
        type: "event",
        event: {
          type: "toolApprovalResolved",
          payload: { approvalId, callId: state.tools.find((t) => t.approvalId === approvalId)?.id ?? "", allowed: allow },
        },
      });
      await call("approve_tool_call", { approvalId, allow }).catch(() => undefined);
    },
    [call, state.tools],
  );

  const reset = useCallback(() => dispatch({ type: "reset" }), []);
  const settle = useCallback(() => dispatch({ type: "settled" }), []);
  const clearError = useCallback(() => dispatch({ type: "clearError" }), []);

  return { state, send, regenerate, stop, decide, reset, settle, clearError, dispatch };
}
