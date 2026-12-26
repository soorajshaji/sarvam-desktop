import { Check, ChevronDown } from "lucide-react";
import { useState } from "react";
import { cx, useDismiss } from "../ui";

export type Mode = "plan" | "edit";
export type Approval = "supervised" | "accept_edits" | "auto";

const MODES: { value: Mode; label: string; help: string }[] = [
  { value: "plan", label: "Plan", help: "Reads and plans. Doesn't change files." },
  { value: "edit", label: "Edit", help: "Makes the changes." },
];

const APPROVALS: { value: Approval; label: string; help: string }[] = [
  { value: "supervised", label: "Supervised", help: "Asks before every file change and risky command." },
  { value: "accept_edits", label: "Accept file changes", help: "File changes in this chat's folders run. Risky commands ask." },
  { value: "auto", label: "Approve for me", help: "Everything runs. Reading passwords or keys and changing startup or Sarvam's settings still ask." },
];

const SHORT: Record<Approval, string> = { supervised: "Supervised", accept_edits: "Accept edits", auto: "Auto" };

interface Props {
  mode: Mode;
  approval: Approval;
  onModeChange: (m: Mode) => void;
  onApprovalChange: (a: Approval) => void;
  disabled?: boolean;
}

/** Composer picker: plan or edit, and how often tools ask. */
export function ModeSelector({ mode, approval, onModeChange, onApprovalChange, disabled }: Props) {
  const [open, setOpen] = useState(false);
  const ref = useDismiss(open, () => setOpen(false));
  const item = (checked: boolean, label: string, help: string, onClick: () => void, key: string) => (
    <button
      key={key}
      type="button"
      role="menuitemradio"
      aria-checked={checked}
      onClick={onClick}
      className="flex w-full items-start gap-2 rounded-lg px-2.5 py-2 text-left hover:bg-raised"
    >
      <span className="min-w-0 flex-1">
        <span className="block text-[14px] text-fg">{label}</span>
        <span className="block text-[12px] text-faint">{help}</span>
      </span>
      {checked && <Check className="mt-0.5 size-4 text-accent" />}
    </button>
  );
  return (
    <div ref={ref} className="relative">
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label="Mode and approvals"
        disabled={disabled}
        onClick={() => setOpen((o) => !o)}
        className={cx(
          "inline-flex h-8 items-center gap-1 rounded-lg px-2 text-[13px] transition-colors duration-150 hover:bg-raised hover:text-fg disabled:opacity-45",
          mode === "plan" ? "text-accent" : "text-muted",
        )}
      >
        <span className={mode === "plan" ? "text-accent" : "text-fg"}>{mode === "plan" ? "Plan" : "Edit"}</span>
        <span className="text-faint">· {SHORT[approval]}</span>
        <ChevronDown className="size-3.5" />
      </button>
      {open && (
        <div
          role="menu"
          aria-label="Mode and approvals"
          className="animate-pop absolute right-0 bottom-10 z-40 w-80 rounded-xl border border-line bg-modal p-1.5 shadow-pop"
        >
          <div className="px-2.5 pt-1 pb-1 text-[12px] font-medium text-faint">Mode</div>
          {MODES.map((m) => item(m.value === mode, m.label, m.help, () => onModeChange(m.value), m.value))}
          <div className="mx-1 my-1.5 border-t border-line" />
          <div className="px-2.5 pt-1 pb-1 text-[12px] font-medium text-faint">Approvals</div>
          {APPROVALS.map((a) => item(a.value === approval, a.label, a.help, () => onApprovalChange(a.value), a.value))}
        </div>
      )}
    </div>
  );
}
