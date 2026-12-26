import { describe, expect, it } from "vitest";
import { chatStreamReducer, initialStreamState, type ChatStreamState, type StreamAction } from "./useChatStream";
import type { UiEvent } from "../types/ipc";

const fold = (events: UiEvent[], start: StreamAction[] = [{ type: "start" }]): ChatStreamState =>
  [...start, ...events.map((event) => ({ type: "event", event }) as StreamAction)].reduce(
    chatStreamReducer,
    initialStreamState,
  );

const finished = (stop: "finished" | "cancelled" | "failed" | "maxIterations" = "finished"): UiEvent => ({
  type: "runFinished",
  payload: { runId: "r1", threadId: "t1", stop },
});

const usage = { promptTokens: 10, completionTokens: 5, totalTokens: 15 };

describe("chatStreamReducer", () => {
  it("text only", () => {
    const s = fold([
      { type: "textDelta", payload: "Hello" },
      { type: "textDelta", payload: " world" },
      { type: "done", payload: { usage, finishReason: "stop" } },
      finished(),
    ]);
    expect(s.text).toBe("Hello world");
    expect(s.thinking).toBe("");
    expect(s.status).toBe("finished");
    expect(s.usage?.totalTokens).toBe(15);
    expect(s.finishReason).toBe("stop");
    expect(s.threadId).toBe("t1");
  });

  it("reasoning then text", () => {
    const s = fold([
      { type: "thinkingDelta", payload: "Let me " },
      { type: "thinkingDelta", payload: "think." },
      { type: "textDelta", payload: "नमस्ते" },
    ]);
    expect(s.thinking).toBe("Let me think.");
    expect(s.text).toBe("नमस्ते");
    expect(s.status).toBe("streaming");
  });

  it("tool events update badges and separate turns", () => {
    const s = fold([
      { type: "textDelta", payload: "Checking." },
      { type: "toolCallStart", payload: { id: "c1", name: "echo", args: { text: "hi" } } },
      { type: "toolCallStart", payload: { id: "c2", name: "add", args: { a: 1, b: 2 } } },
      { type: "toolCallResult", payload: { id: "c1", output: "hi", isError: false } },
      { type: "toolCallResult", payload: { id: "c2", output: "Error: boom", isError: true } },
      { type: "textDelta", payload: "Done." },
      finished(),
    ]);
    expect(s.tools.map((t) => [t.id, t.status, t.output])).toEqual([
      ["c1", "success", "hi"],
      ["c2", "error", "Error: boom"],
    ]);
    expect(s.text).toBe("Checking.\n\nDone.");
  });

  it("error event then failed run", () => {
    const s = fold([
      { type: "error", payload: { kind: "quota", message: "quota exceeded" } },
      { type: "done", payload: { usage: null, finishReason: null } },
      finished("failed"),
    ]);
    expect(s.status).toBe("error");
    expect(s.error).toEqual({ kind: "quota", message: "quota exceeded" });
  });

  it("cancelled run keeps partial text and marks running tools as errors", () => {
    const s = fold([
      { type: "textDelta", payload: "Half" },
      { type: "toolCallStart", payload: { id: "c1", name: "slow", args: {} } },
      finished("cancelled"),
    ]);
    expect(s.status).toBe("cancelled");
    expect(s.text).toBe("Half");
    expect(s.tools[0].status).toBe("error");
  });

  it("events arriving before 'started' are not lost", () => {
    const s = [
      { type: "start" } as StreamAction,
      { type: "event", event: { type: "textDelta", payload: "early" } } as StreamAction,
      { type: "started", runId: "r9" } as StreamAction,
    ].reduce(chatStreamReducer, initialStreamState);
    expect(s.text).toBe("early");
    expect(s.runId).toBe("r9");
  });

  it("command failure sets error", () => {
    const s = [{ type: "start" } as StreamAction, { type: "failed", error: { kind: "noApiKey", message: "x" } } as StreamAction].reduce(
      chatStreamReducer,
      initialStreamState,
    );
    expect(s.status).toBe("error");
    expect(s.error?.kind).toBe("noApiKey");
  });

  it("approval prompt after toolCallStart, then allowed", () => {
    const s = fold([
      { type: "toolCallStart", payload: { id: "c1", name: "mcp-echo__echo", args: { text: "x" } } },
      {
        type: "toolApprovalRequired",
        payload: { approvalId: "a1", callId: "c1", name: "mcp-echo__echo", server: "mcp-echo", tool: "echo", args: { text: "x" } },
      },
    ]);
    expect(s.tools).toHaveLength(1);
    expect(s.tools[0]).toMatchObject({ status: "awaitingApproval", approvalId: "a1", server: "mcp-echo" });
    const allowed = chatStreamReducer(s, {
      type: "event",
      event: { type: "toolApprovalResolved", payload: { approvalId: "a1", callId: "c1", allowed: true } },
    });
    expect(allowed.tools[0]).toMatchObject({ status: "running", approvalId: undefined });
    const done = chatStreamReducer(allowed, {
      type: "event",
      event: { type: "toolCallResult", payload: { id: "c1", output: "x", isError: false } },
    });
    expect(done.tools[0].status).toBe("success");
  });

  it("approval prompt can arrive before toolCallStart without duplicating", () => {
    const s = fold([
      {
        type: "toolApprovalRequired",
        payload: { approvalId: "a1", callId: "c1", name: "srv__t", server: "srv", tool: "t", args: {} },
      },
      { type: "toolCallStart", payload: { id: "c1", name: "srv__t", args: {} } },
      { type: "toolApprovalResolved", payload: { approvalId: "a1", callId: "c1", allowed: false } },
      { type: "toolCallResult", payload: { id: "c1", output: "Error: denied by user", isError: true } },
    ]);
    expect(s.tools).toHaveLength(1);
    expect(s.tools[0]).toMatchObject({ status: "error", output: "Error: denied by user" });
  });

  it("live text and tools keep their order", () => {
    const s = fold([
      { type: "textDelta", payload: "Let me " },
      { type: "textDelta", payload: "look." },
      { type: "toolCallStart", payload: { id: "c1", name: "read_file", args: {} } },
      { type: "toolCallResult", payload: { id: "c1", output: "x", isError: false } },
      { type: "textDelta", payload: "Done." },
    ]);
    expect(s.parts).toEqual([
      { kind: "text", text: "Let me look." },
      { kind: "tool", id: "c1" },
      { kind: "text", text: "Done." },
    ]);
  });

  it("live command output is appended to its tool", () => {
    const s = fold([
      { type: "toolCallStart", payload: { id: "c1", name: "run_command", args: { command: "x" } } },
      { type: "toolOutput", payload: { callId: "c1", chunk: "1\n2\n" } },
      { type: "toolOutput", payload: { callId: "c1", chunk: "3\n" } },
      { type: "toolOutput", payload: { callId: "other", chunk: "ignored" } },
    ]);
    expect(s.tools[0].liveOutput).toBe("1\n2\n3\n");
  });

  it("approval reason is kept on the tool", () => {
    const s = fold([
      {
        type: "toolApprovalRequired",
        payload: { approvalId: "a1", callId: "c1", name: "run_command", server: "computer", tool: "run_command", args: {}, reason: "Deletes files" },
      },
    ]);
    expect(s.tools[0].reason).toBe("Deletes files");
  });

  it("new start clears previous run", () => {
    const s = fold([{ type: "textDelta", payload: "old" }, finished()], [{ type: "start" }]);
    const next = chatStreamReducer(s, { type: "start" });
    expect(next.text).toBe("");
    expect(next.status).toBe("streaming");
  });
});
