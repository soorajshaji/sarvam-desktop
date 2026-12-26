import { Check, ChevronDown } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { reasoningOptions, selectableModels } from "../../lib/reasoning";
import type { ModelInfo } from "../../types/ipc";
import { cx, useDismiss, useMenuMaxHeight } from "../ui";

interface Props {
  models: ModelInfo[];
  model: string;
  reasoning: string;
  onModelChange: (id: string) => void;
  onReasoningChange: (value: string) => void;
  disabled?: boolean;
}

function formatContext(n: number | null) {
  if (!n) return null;
  return n >= 1_000_000 ? `${Math.round(n / 1_048_576)}M context` : `${Math.round(n / 1024)}K context`;
}

/** Composer model picker: models first, reasoning level below. */
export function ModelSelector({ models, model, reasoning, onModelChange, onReasoningChange, disabled }: Props) {
  const [open, setOpen] = useState(false);
  const ref = useDismiss(open, () => setOpen(false));
  const maxHeight = useMenuMaxHeight(ref, open);
  const listRef = useRef<HTMLDivElement>(null);
  const list = selectableModels(models);

  // Bring the selected model into view when the menu opens.
  useLayoutEffect(() => {
    if (!open) return;
    listRef.current?.querySelector<HTMLElement>('[aria-checked="true"]')?.scrollIntoView?.({ block: "nearest" });
  }, [open, maxHeight]);
  const current = list.find((m) => m.id === model);
  const efforts = reasoningOptions(current);
  const effortLabel = efforts?.find((o) => o.value === reasoning)?.label;

  return (
    <div ref={ref} className="relative">
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label="Model and reasoning"
        disabled={disabled || list.length === 0}
        onClick={() => setOpen((o) => !o)}
        className="inline-flex h-8 items-center gap-1 rounded-lg px-2 text-[13px] text-muted transition-colors duration-150 hover:bg-raised hover:text-fg disabled:opacity-45"
      >
        <span className="text-fg">{current?.displayName ?? (list.length ? "Choose model" : "Loading models…")}</span>
        {effortLabel && efforts && reasoning !== "default" && <span className="text-faint">· {effortLabel}</span>}
        <ChevronDown className="size-3.5" />
      </button>
      {open && (
        <div
          role="menu"
          aria-label="Models"
          style={{ maxHeight }}
          className="animate-pop absolute right-0 bottom-10 z-40 flex max-h-[min(32rem,calc(100vh-8rem))] w-72 flex-col rounded-xl border border-line bg-modal p-1.5 shadow-pop"
        >
          <div ref={listRef} data-testid="model-list" className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
          {list.map((m) => (
            <button
              key={m.id}
              type="button"
              role="menuitemradio"
              aria-checked={m.id === model}
              onClick={() => onModelChange(m.id)}
              className="flex w-full items-start gap-2 rounded-lg px-2.5 py-2 text-left hover:bg-raised"
            >
              <span className="min-w-0 flex-1">
                <span className="block text-[14px] text-fg">{m.displayName}</span>
                <span className="block text-[12px] text-faint">
                  {[formatContext(m.contextLength), m.reasoning ? "Reasoning" : null].filter(Boolean).join(" · ")}
                </span>
              </span>
              {m.id === model && <Check className="mt-0.5 size-4 text-accent" />}
            </button>
          ))}
          </div>
          {efforts && (
            <div className="shrink-0">
              <div className="mx-1 my-1.5 border-t border-line" />
              <div className="px-2.5 pt-1 pb-1.5 text-[12px] font-medium text-faint">Reasoning</div>
              <div role="group" aria-label="Reasoning" className="flex flex-wrap gap-1 px-1.5 pb-1">
                {efforts.map((o) => (
                  <button
                    key={o.value}
                    type="button"
                    role="menuitemradio"
                    aria-checked={o.value === reasoning}
                    data-value={o.value}
                    onClick={() => onReasoningChange(o.value)}
                    className={cx(
                      "h-7 rounded-md px-2.5 text-[12px] transition-colors duration-150",
                      o.value === reasoning ? "bg-accent-soft text-accent" : "text-muted hover:bg-raised hover:text-fg",
                    )}
                  >
                    {o.label}
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
