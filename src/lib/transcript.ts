import type { AttachmentInfo, MessageRow, MessageStatus } from "../types/ipc";

export type ToolState = "awaitingApproval" | "running" | "success" | "error";

export interface ToolView {
  id: string;
  name: string;
  args: unknown;
  status: ToolState;
  output?: string;
  /** Set while waiting for the user to allow/deny. */
  approvalId?: string;
  server?: string;
  /** Why approval is needed (built-in computer tools). */
  reason?: string;
  /** Output streamed while a command runs. */
  liveOutput?: string;
}

/** Text and tool calls of a reply, in the order they happened. */
export type ReplyPart = { kind: "text"; text: string } | { kind: "tool"; id: string };

export type TranscriptItem =
  | { kind: "user"; id: string; text: string; attachments?: AttachmentInfo[] }
  | {
      kind: "assistant";
      id: string;
      /** All text joined (for copying). */
      text: string;
      reasoning: string;
      tools: ToolView[];
      status: MessageStatus;
      /** Display order of text and tools. */
      parts?: ReplyPart[];
      /** Every stored row merged into this bubble (for jumping to a search hit). */
      rowIds?: string[];
    };

/** Append text to `parts`, joining it to a text part at the end. */
export function pushText(parts: ReplyPart[], text: string, sep = ""): ReplyPart[] {
  const last = parts.at(-1);
  if (last?.kind === "text") return [...parts.slice(0, -1), { kind: "text", text: last.text + sep + text }];
  return [...parts, { kind: "text", text }];
}

function parseArgs(raw: string): unknown {
  try {
    return raw.trim() ? JSON.parse(raw) : {};
  } catch {
    return raw;
  }
}

/**
 * Turn stored rows into display items. Tool rows are attached to the
 * assistant message that requested them; consecutive assistant rows of one
 * run (tool-call turn, then the answer) are merged into one bubble.
 */
export function buildTranscript(rows: MessageRow[]): TranscriptItem[] {
  const items: TranscriptItem[] = [];
  let current: Extract<TranscriptItem, { kind: "assistant" }> | null = null;
  for (const r of rows) {
    if (r.role === "user") {
      current = null;
      const attachments = r.attachments?.length ? r.attachments : undefined;
      items.push({ kind: "user", id: r.id, text: r.content ?? "", ...(attachments && { attachments }) });
    } else if (r.role === "assistant") {
      if (!current) {
        current = { kind: "assistant", id: r.id, text: "", reasoning: "", tools: [], status: "complete", rowIds: [], parts: [] };
        items.push(current);
      }
      current.rowIds?.push(r.id);
      if (r.content) {
        current.text = current.text ? `${current.text}\n\n${r.content}` : r.content;
        current.parts = pushText(current.parts ?? [], r.content, "\n\n");
      }
      if (r.reasoning) current.reasoning = current.reasoning ? `${current.reasoning}\n\n${r.reasoning}` : r.reasoning;
      for (const c of r.toolCalls ?? []) {
        current.tools.push({ id: c.id, name: c.function.name, args: parseArgs(c.function.arguments), status: "error" });
        current.parts = [...(current.parts ?? []), { kind: "tool", id: c.id }];
      }
      if (r.status !== "complete") current.status = r.status;
    } else if (r.role === "tool" && current) {
      const t = current.tools.find((x) => x.id === r.toolCallId);
      if (t) {
        t.output = r.content ?? "";
        t.status = t.output.startsWith("Error: ") ? "error" : "success";
      }
    }
  }
  return items;
}
