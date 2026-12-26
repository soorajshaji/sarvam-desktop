import { ArrowUp, FolderClosed, Square, Upload } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { PendingFile } from "../../hooks/useFileDrop";
import type { TranscriptItem } from "../../lib/transcript";
import type { CmdError, FileChange, UndoResult } from "../../types/ipc";
import { cx } from "../ui";
import { AttachmentChip } from "./AttachmentChip";
import { FilesChanged } from "./FilesChanged";
import { ErrorBanner } from "./ErrorBanner";
import type { CodeBlockInfo } from "./Markdown";
import { MessageBubble, type RetryOptions } from "./MessageBubble";

interface Props {
  items: TranscriptItem[];
  /** The in-flight assistant reply, if any. */
  live: TranscriptItem | null;
  streaming: boolean;
  canSend: boolean;
  error: CmdError | null;
  /** Chat title shown in the header (null on a new chat). */
  title?: string | null;
  /** Project of this chat, shown in the header and greeting. */
  projectName?: string | null;
  /** Right side of the header. */
  headerActions?: React.ReactNode;
  /** Model picker rendered inside the composer. */
  picker?: React.ReactNode;
  /** Name used in the new-chat greeting. */
  greetingName?: string;
  /** Short note under the composer (e.g. connected tools). */
  composerNote?: React.ReactNode;
  /** Card above the composer (e.g. code graph setup). */
  notice?: React.ReactNode;
  /** Files dropped into the composer. */
  attachments?: PendingFile[];
  onRemoveAttachment?: (key: string) => void;
  /** A file is being dragged over the window. */
  dragging?: boolean;
  onSend: (prompt: string) => void;
  onStop: () => void;
  onRetry?: () => void;
  onDismissError: () => void;
  onOpenSettings: () => void;
  onToolDecision?: (approvalId: string, allow: boolean) => void;
  renderCodeActions?: (block: CodeBlockInfo) => React.ReactNode;
  /** Edit and resend a user message. */
  onEditMessage?: (id: string, text: string) => void;
  /** Retry menu on the last reply. */
  retry?: RetryOptions;
  /** Scroll to and highlight this message (from search). */
  focusMessageId?: string | null;
  onFocused?: () => void;
  /** Files changed by replies in this chat. */
  fileChanges?: FileChange[];
  onUndoChanges?: (userMessageId: string, force: boolean) => Promise<UndoResult>;
}

const STICK_THRESHOLD_PX = 64;

export function greeting(now = new Date()) {
  const h = now.getHours();
  return h < 5 ? "Working late" : h < 12 ? "Good morning" : h < 17 ? "Good afternoon" : "Good evening";
}

function Composer({
  streaming,
  canSend,
  picker,
  attachments = [],
  onRemoveAttachment,
  onSend,
  onStop,
  autoFocus,
}: {
  streaming: boolean;
  canSend: boolean;
  picker?: React.ReactNode;
  attachments?: PendingFile[];
  onRemoveAttachment?: (key: string) => void;
  onSend: (t: string) => void;
  onStop: () => void;
  autoFocus?: boolean;
}) {
  const [draft, setDraft] = useState("");
  const ref = useRef<HTMLTextAreaElement>(null);
  const reading = attachments.some((f) => f.status === "reading");
  const ready = attachments.some((f) => f.status === "ready");
  const hasContent = !!draft.trim() || ready;

  // Grow with content up to ~10 lines.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "0px";
    el.style.height = `${Math.min(el.scrollHeight, 240)}px`;
  }, [draft]);

  useEffect(() => {
    if (!streaming && autoFocus) ref.current?.focus();
  }, [streaming, autoFocus]);

  const submit = () => {
    const text = draft.trim();
    if (!hasContent || reading || streaming || !canSend) return;
    onSend(text);
    setDraft("");
  };

  return (
    <form
      className="rounded-2xl border border-line bg-surface shadow-pop transition-colors focus-within:border-line-strong"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      {attachments.length > 0 && (
        <div className="flex flex-wrap gap-1.5 px-3 pt-3" aria-label="Attached files">
          {attachments.map((f) => (
            <AttachmentChip
              key={f.key}
              name={f.name}
              info={f.info}
              status={f.status}
              error={f.error}
              onRemove={onRemoveAttachment && (() => onRemoveAttachment(f.key))}
            />
          ))}
        </div>
      )}
      <textarea
        ref={ref}
        aria-label="Message"
        rows={1}
        className="block max-h-60 min-h-[52px] w-full resize-none bg-transparent px-4 pt-3.5 pb-1 text-[length:var(--chat-size)] leading-relaxed text-fg outline-none placeholder:text-faint focus-visible:outline-none"
        placeholder={canSend ? "How can I help you today?" : "Add your Sarvam API key in Settings to start"}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            submit();
          }
        }}
      />
      <div className="flex items-center gap-1 px-2.5 pb-2.5">
        <div className="flex-1" />
        {picker}
        {streaming ? (
          <button
            type="button"
            aria-label="Stop"
            title="Stop"
            onClick={onStop}
            className="ml-1 inline-flex size-8 items-center justify-center rounded-lg bg-fg text-bg transition-opacity hover:opacity-85"
          >
            <Square className="size-3.5 fill-current" />
          </button>
        ) : (
          <button
            type="submit"
            aria-label="Send"
            title={reading ? "Reading files…" : "Send"}
            disabled={!hasContent || reading || !canSend}
            className="ml-1 inline-flex size-8 items-center justify-center rounded-lg bg-accent text-accent-fg transition-colors hover:bg-accent-hover disabled:bg-raised disabled:text-faint"
          >
            <ArrowUp className="size-4" strokeWidth={2.4} />
          </button>
        )}
      </div>
    </form>
  );
}

function DropOverlay() {
  return (
    <div className="animate-fade pointer-events-none absolute inset-3 z-30 flex items-center justify-center rounded-2xl border-2 border-dashed border-accent bg-bg/85">
      <div className="text-center">
        <Upload className="mx-auto mb-3 size-6 text-accent" />
        <div className="text-[15px] font-medium text-fg">Drop files to attach</div>
        <div className="mt-1 text-[13px] text-faint">Text and code, PDF, Word, PowerPoint, Excel and OpenDocument files</div>
      </div>
    </div>
  );
}

/** The transcript item that shows stored row `id`. */
function itemFor(items: TranscriptItem[], id: string) {
  return items.find((i) => i.id === id || (i.kind === "assistant" && i.rowIds?.includes(id)));
}

export function ChatPane(props: Props) {
  const { items, live, streaming, canSend, error, focusMessageId, onFocused } = props;
  const scrollRef = useRef<HTMLDivElement>(null);
  const stick = useRef(true);

  // Auto-scroll while the user is at the bottom; pause when they scroll up.
  const onScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < STICK_THRESHOLD_PX;
  };
  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el && stick.current && !focusMessageId) el.scrollTop = el.scrollHeight;
  });

  // Jump to a search hit once its message is rendered.
  useEffect(() => {
    if (!focusMessageId) return;
    const target = itemFor(items, focusMessageId);
    if (!target) return;
    const el = scrollRef.current?.querySelector<HTMLElement>(`[data-message-id="${target.id.replace(/["\\]/g, "\\$&")}"]`);
    if (!el) return;
    stick.current = false;
    el.scrollIntoView?.({ block: "center" });
    el.classList.remove("flash-hit");
    void el.offsetWidth;
    el.classList.add("flash-hit");
    onFocused?.();
  }, [focusMessageId, items, onFocused]);

  const send = (t: string) => {
    stick.current = true;
    props.onSend(t);
  };

  const errorBanner = error && (
    <ErrorBanner error={error} onOpenSettings={props.onOpenSettings} onRetry={props.onRetry} onDismiss={props.onDismissError} />
  );
  const composer = (
    <Composer
      streaming={streaming}
      canSend={canSend}
      picker={props.picker}
      attachments={props.attachments}
      onRemoveAttachment={props.onRemoveAttachment}
      onSend={send}
      onStop={props.onStop}
      autoFocus
    />
  );
  const empty = items.length === 0 && !live;
  const lastAssistant = [...items].reverse().find((i) => i.kind === "assistant");
  // Each reply belongs to the user message before it.
  const replyOwner = new Map<string, string>();
  let owner: string | null = null;
  for (const it of items) {
    if (it.kind === "user") owner = it.id;
    else if (owner) replyOwner.set(it.id, owner);
  }
  const changesByUser = new Map<string, FileChange[]>();
  for (const c of props.fileChanges ?? []) changesByUser.set(c.userMessageId, [...(changesByUser.get(c.userMessageId) ?? []), c]);
  const editable = !streaming && props.onEditMessage;

  return (
    <section className="relative flex h-full min-w-0 flex-1 flex-col bg-bg">
      <header className="flex h-14 shrink-0 items-center gap-2 px-5">
        {props.projectName && (
          <span className="flex max-w-[40%] shrink-0 items-center gap-1.5 text-[14px] text-faint">
            <FolderClosed className="size-4 shrink-0" />
            <span className="truncate">{props.projectName}</span>
            {props.title && <span aria-hidden>/</span>}
          </span>
        )}
        <h1 className={cx("min-w-0 flex-1 truncate text-[14px]", props.title ? "text-fg" : "text-transparent")}>{props.title ?? "New chat"}</h1>
        {props.headerActions}
      </header>

      {empty ? (
        <div className="flex min-h-0 flex-1 flex-col items-center justify-center px-6 pb-[12vh]">
          <div className="w-full max-w-[720px]">
            <h2 className="mb-8 text-center text-[30px] leading-tight font-normal tracking-[-0.02em] text-fg" style={{ fontFamily: "var(--chat-font)" }}>
              {greeting()}
              {props.greetingName ? `, ${props.greetingName}` : ""}
            </h2>
            {props.projectName && (
              <p className="-mt-5 mb-6 flex items-center justify-center gap-1.5 text-center text-[13px] text-faint">
                <FolderClosed className="size-3.5" />
                New chat in {props.projectName}
              </p>
            )}
            {props.notice && <div className="mb-3">{props.notice}</div>}
            {errorBanner && <div className="mb-3">{errorBanner}</div>}
            {composer}
            {props.composerNote && <div className="mt-3 text-center text-[12px] text-faint">{props.composerNote}</div>}
          </div>
        </div>
      ) : (
        <>
          <div ref={scrollRef} onScroll={onScroll} data-testid="chat-scroll" className="min-h-0 flex-1 overflow-y-auto">
            <div className="mx-auto flex max-w-[720px] flex-col gap-6 px-6 pt-2 pb-10">
              {items.map((item, i) => {
                const bubble = (
                  <MessageBubble
                    key={item.id}
                    item={item}
                    onToolDecision={props.onToolDecision}
                    renderCodeActions={props.renderCodeActions}
                    onEdit={editable && item.kind === "user" ? props.onEditMessage : undefined}
                    retry={!streaming && !live && item === lastAssistant ? props.retry : undefined}
                  />
                );
                // After the last bubble of a reply: the files it changed.
                const endOfReply = item.kind === "assistant" && items[i + 1]?.kind !== "assistant";
                const userId = endOfReply ? replyOwner.get(item.id) : undefined;
                const changes = userId ? (changesByUser.get(userId) ?? []) : [];
                if (!changes.length) return bubble;
                return (
                  <div key={item.id}>
                    {bubble}
                    <FilesChanged changes={changes} busy={streaming} onUndo={props.onUndoChanges && ((force) => props.onUndoChanges!(userId!, force))} />
                  </div>
                );
              })}
              {live && (
                <MessageBubble item={live} streaming={streaming} onToolDecision={props.onToolDecision} renderCodeActions={props.renderCodeActions} />
              )}
            </div>
          </div>
          <div className="mx-auto w-full max-w-[768px] shrink-0 px-6 pb-4">
            {props.notice && <div className="mb-3">{props.notice}</div>}
            {errorBanner && <div className="mb-3">{errorBanner}</div>}
            {composer}
            <p className="mt-2 text-center text-[11.5px] text-faint">Sarvam can make mistakes. Check important information.</p>
          </div>
        </>
      )}
      {props.dragging && <DropOverlay />}
    </section>
  );
}
