import { ChevronRight, Sparkles } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { cx } from "../ui";

interface Props {
  text: string;
  /** True while the reply is still streaming. */
  streaming: boolean;
}

/** Collapsible reasoning trace: open while streaming, collapses when done. */
export function ThinkingBlock({ text, streaming }: Props) {
  const [open, setOpen] = useState(streaming);
  const wasStreaming = useRef(streaming);

  useEffect(() => {
    if (streaming && !wasStreaming.current) setOpen(true);
    if (!streaming && wasStreaming.current) setOpen(false);
    wasStreaming.current = streaming;
  }, [streaming]);

  if (!text) return null;
  return (
    <div className="mb-3">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
        className="group inline-flex h-7 items-center gap-1.5 rounded-lg pr-2 pl-1 text-[13px] text-faint transition-colors hover:text-fg"
      >
        <Sparkles className={cx("size-3.5", streaming && "animate-pulse text-accent")} />
        <span>{streaming ? "Thinking…" : "Thought process"}</span>
        <ChevronRight className={cx("size-3.5 transition-transform duration-200", open && "rotate-90")} />
      </button>
      {open && (
        <div
          data-testid="thinking-text"
          className="animate-fade mt-1 ml-[7px] max-h-80 overflow-y-auto border-l border-line-strong pl-4 text-[13.5px] leading-relaxed whitespace-pre-wrap text-faint"
        >
          {text}
        </div>
      )}
    </div>
  );
}
