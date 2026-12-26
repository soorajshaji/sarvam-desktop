import { describe, expect, it } from "vitest";
import type { MessageRow } from "../types/ipc";
import { buildTranscript } from "./transcript";

let seq = 0;
const row = (p: Partial<MessageRow>): MessageRow => ({
  id: `m${++seq}`,
  threadId: "t",
  seq,
  role: "user",
  content: null,
  reasoning: null,
  toolCalls: null,
  toolCallId: null,
  status: "complete",
  createdAt: 0,
  ...p,
});

describe("buildTranscript", () => {
  it("merges a tool round trip into one assistant bubble", () => {
    const items = buildTranscript([
      row({ role: "user", content: "use tool echo hi" }),
      row({
        role: "assistant",
        reasoning: "r1",
        toolCalls: [{ id: "c1", type: "function", function: { name: "echo", arguments: '{"text":"hi"}' } }],
      }),
      row({ role: "tool", toolCallId: "c1", content: "hi" }),
      row({ role: "assistant", content: "The tool returned hi", reasoning: "r2" }),
      row({ role: "user", content: "next" }),
      row({ role: "assistant", content: "partial", status: "cancelled" }),
    ]);
    expect(items.map((i) => i.kind)).toEqual(["user", "assistant", "user", "assistant"]);
    const a = items[1];
    if (a.kind !== "assistant") throw new Error();
    expect(a.text).toBe("The tool returned hi");
    expect(a.reasoning).toBe("r1\n\nr2");
    expect(a.tools).toEqual([{ id: "c1", name: "echo", args: { text: "hi" }, status: "success", output: "hi" }]);
    const b = items[3];
    expect(b.kind === "assistant" && b.status).toBe("cancelled");
  });

  it("keeps text and tool calls in the order they happened", () => {
    const call = (id: string) => ({ id, type: "function" as const, function: { name: "read_file", arguments: "{}" } });
    const items = buildTranscript([
      row({ role: "user", content: "check the code" }),
      row({ role: "assistant", content: "Let me look.", toolCalls: [call("a")] }),
      row({ role: "tool", toolCallId: "a", content: "x" }),
      row({ role: "assistant", content: "Now the backend.", toolCalls: [call("b")] }),
      row({ role: "tool", toolCallId: "b", content: "y" }),
      row({ role: "assistant", content: "Here is what exists." }),
    ]);
    const a = items[1];
    if (a.kind !== "assistant") throw new Error();
    expect(a.parts).toEqual([
      { kind: "text", text: "Let me look." },
      { kind: "tool", id: "a" },
      { kind: "text", text: "Now the backend." },
      { kind: "tool", id: "b" },
      { kind: "text", text: "Here is what exists." },
    ]);
  });

  it("marks tool errors and unanswered calls", () => {
    const items = buildTranscript([
      row({ role: "user", content: "q" }),
      row({
        role: "assistant",
        toolCalls: [
          { id: "a", type: "function", function: { name: "x", arguments: "{bad" } },
          { id: "b", type: "function", function: { name: "y", arguments: "" } },
        ],
      }),
      row({ role: "tool", toolCallId: "a", content: "Error: denied by user" }),
    ]);
    const a = items[1];
    if (a.kind !== "assistant") throw new Error();
    expect(a.tools.map((t) => [t.status, t.args])).toEqual([
      ["error", "{bad"],
      ["error", {}],
    ]);
  });
});
