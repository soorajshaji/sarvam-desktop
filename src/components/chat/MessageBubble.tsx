import { Check, Copy, Pencil, RotateCcw } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { selectableModels } from "../../lib/reasoning";
import type { TranscriptItem } from "../../lib/transcript";
import type { ModelInfo } from "../../types/ipc";
import { Badge, Button, IconButton, useDismiss, useMenuMaxHeight } from "../ui";
import { AttachmentChip } from "./AttachmentChip";
import type { CodeBlockInfo } from "./Markdown";
import { Markdown } from "./Markdown";
import { ThinkingBlock } from "./ThinkingBlock";
import { ToolCallBadge } from "./ToolCallBadge";

/** Retry the last reply, with the current model or another one. */
export interface RetryOptions {
  models: ModelInfo[];
  current: string;
  onRetry: (modelId: string) => void;
}

interface Props {
  item: TranscriptItem;
  streaming?: boolean;
  onToolDecision?: (approvalId: string, allow: boolean) => void;
  renderCodeActions?: (block: CodeBlockInfo) => React.ReactNode;
  /** User messages: edit and resend. Absent while a reply is running. */
  onEdit?: (id: string, text: string) => void;
  /** Last assistant reply only. */
  retry?: RetryOptions;
}

function CopyButton({ text, label = "Copy reply" }: { text: string; label?: string }) {
  const [done, setDone] = useState(false);
  return (
    <IconButton
      label={done ? "Copied" : label}
      size="sm"
      onClick={() =>
        void navigator.clipboard?.writeText(text).then(() => {
          setDone(true);
          setTimeout(() => setDone(false), 1400);
        })
      }
    >
      {done ? <Check className="size-4" /> : <Copy className="size-4" />}
    </IconButton>
  );
}

function RetryMenu({ models, current, onRetry }: RetryOptions) {
  const [open, setOpen] = useState(false);
  const ref = useDismiss(open, () => setOpen(false));
  const maxHeight = useMenuMaxHeight(ref, open, 32);
  const list = selectableModels(models);
  return (
    <div ref={ref} className="relative">
      <IconButton label="Retry" size="sm" aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        <RotateCcw className="size-4" />
      </IconButton>
      {open && (
        <div
          role="menu"
          aria-label="Retry with"
          style={{ maxHeight }}
          className="animate-pop absolute bottom-8 left-0 z-40 flex max-h-[min(24rem,calc(100vh-8rem))] w-64 flex-col rounded-xl border border-line bg-modal p-1.5 shadow-pop"
        >
          <div className="shrink-0 px-2.5 pt-1 pb-1.5 text-[12px] font-medium text-faint">Retry with</div>
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
            {list.map((m) => (
              <button
                key={m.id}
                type="button"
                role="menuitem"
                onClick={() => {
                  setOpen(false);
                  onRetry(m.id);
                }}
                className="flex h-8 w-full items-center gap-2 rounded-lg px-2.5 text-left text-[13px] text-fg hover:bg-raised"
              >
                <span className="min-w-0 flex-1 truncate">{m.displayName}</span>
                {m.id === current && <span className="text-[12px] text-faint">Current</span>}
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

function UserEditor({ initial, onCancel, onSave }: { initial: string; onCancel: () => void; onSave: (t: string) => void }) {
  const [draft, setDraft] = useState(initial);
  const ref = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "0px";
    el.style.height = `${Math.min(el.scrollHeight, 320)}px`;
  }, [draft]);
  useLayoutEffect(() => {
    const el = ref.current;
    el?.focus();
    el?.setSelectionRange(el.value.length, el.value.length);
  }, []);
  const save = () => draft.trim() && onSave(draft.trim());
  return (
    <div className="w-full rounded-2xl border border-line-strong bg-surface p-2.5">
      <textarea
        ref={ref}
        aria-label="Edit message"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") onCancel();
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            save();
          }
        }}
        className="block w-full resize-none bg-transparent px-1.5 py-1 text-[length:var(--chat-size)] leading-relaxed text-fg outline-none"
      />
      <div className="mt-1.5 flex items-center justify-end gap-2">
        <span className="mr-auto px-1.5 text-[12px] text-faint">Replies after this message will be replaced.</span>
        <Button size="sm" variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button size="sm" variant="primary" disabled={!draft.trim()} onClick={save}>
          Send
        </Button>
      </div>
    </div>
  );
}

export function MessageBubble({ item, streaming = false, onToolDecision, renderCodeActions, onEdit, retry }: Props) {
  const [editing, setEditing] = useState(false);
  if (item.kind === "user") {
    const files = item.attachments ?? [];
    if (editing && onEdit) {
      return (
        <div className="flex justify-end" data-message-id={item.id}>
          <UserEditor
            initial={item.text}
            onCancel={() => setEditing(false)}
            onSave={(t) => {
              setEditing(false);
              onEdit(item.id, t);
            }}
          />
        </div>
      );
    }
    return (
      <div className="group flex flex-col items-end gap-1.5" data-message-id={item.id}>
        {files.length > 0 && (
          <div className="flex max-w-[85%] flex-wrap justify-end gap-1.5">
            {files.map((f) => (
              <AttachmentChip key={f.id} name={f.name} info={f} />
            ))}
          </div>
        )}
        {item.text && (
          <div className="max-w-[85%] rounded-2xl bg-surface px-4 py-2.5 text-[length:var(--chat-size)] leading-relaxed whitespace-pre-wrap text-fg">
            {item.text}
          </div>
        )}
        {(onEdit || item.text) && (
          <div className="flex h-7 items-center gap-0.5 opacity-0 transition-opacity duration-150 group-hover:opacity-100 focus-within:opacity-100">
            {item.text && <CopyButton text={item.text} label="Copy message" />}
            {onEdit && (
              <IconButton label="Edit message" size="sm" onClick={() => setEditing(true)}>
                <Pencil className="size-4" />
              </IconButton>
            )}
          </div>
        )}
      </div>
    );
  }
  const showCursor = streaming && !item.text && !item.reasoning && item.tools.length === 0;
  const byId = new Map(item.tools.map((t) => [t.id, t]));
  // Text and tools in the order they happened; tools missing from `parts` go last.
  const parts = item.parts?.length ? item.parts : [...item.tools.map((t) => ({ kind: "tool" as const, id: t.id })), ...(item.text ? [{ kind: "text" as const, text: item.text }] : [])];
  const placed = new Set(parts.flatMap((p) => (p.kind === "tool" ? [p.id] : [])));
  return (
    <div className="group" data-testid="assistant-message" data-status={item.status} data-message-id={item.id}>
      <ThinkingBlock text={item.reasoning} streaming={streaming && !item.text} />
      {parts.map((p, i) => {
        if (p.kind === "text") return p.text.trim() ? <Markdown key={`t${i}`} text={p.text} renderCodeActions={renderCodeActions} /> : null;
        const t = byId.get(p.id);
        return t ? <ToolCallBadge key={t.id} tool={t} onDecision={onToolDecision} /> : null;
      })}
      {item.tools
        .filter((t) => !placed.has(t.id))
        .map((t) => (
          <ToolCallBadge key={t.id} tool={t} onDecision={onToolDecision} />
        ))}
      {showCursor && <span className="inline-block size-3 animate-pulse rounded-full bg-accent" aria-label="Sarvam is replying" />}
      <div className="mt-2 flex h-7 items-center gap-1">
        {item.status === "cancelled" && (
          <span data-testid="status-badge">
            <Badge>Stopped</Badge>
          </span>
        )}
        {item.status === "error" && (
          <span data-testid="status-badge">
            <Badge tone="danger">Error</Badge>
          </span>
        )}
        {!streaming && (item.text || retry) && (
          <span className="flex items-center gap-0.5 opacity-0 transition-opacity duration-150 group-hover:opacity-100 focus-within:opacity-100 has-[[aria-expanded=true]]:opacity-100">
            {item.text && <CopyButton text={item.text} />}
            {retry && <RetryMenu {...retry} />}
          </span>
        )}
      </div>
    </div>
  );
}
