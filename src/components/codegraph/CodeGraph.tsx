// Code graph status in the chat header, and the setup card shown when
// codegraph isn't installed or the graph can't be built.
import { Check, ChevronRight, CircleAlert, Copy, Loader2, Network, X } from "lucide-react";
import { useState } from "react";
import type { CmdError, CodeGraphInfo, CodeGraphInstallProgress } from "../../types/ipc";
import { Button, IconButton, cx } from "../ui";

export const INSTALL_COMMANDS = [
  { label: "PowerShell", command: "irm https://raw.githubusercontent.com/colbymchenry/codegraph/main/install.ps1 | iex" },
  { label: "npm", command: "npm i -g @colbymchenry/codegraph" },
];

const PHASE: Record<CodeGraphInstallProgress["phase"], string> = {
  checksums: "Getting the release…",
  downloading: "Downloading",
  verifying: "Checking the download…",
  unpacking: "Unpacking…",
  done: "Installed",
};

const mb = (b: number) => (b / 1_048_576).toFixed(1);

export function progressText(p: CodeGraphInstallProgress | null): string {
  if (!p) return "Starting…";
  if (p.phase !== "downloading") return PHASE[p.phase];
  return p.total ? `Downloading ${mb(p.bytes)} of ${mb(p.total)} MB` : `Downloading ${mb(p.bytes)} MB`;
}

/** Small status in the chat header. Opens the setup card when there's something to do. */
export function CodeGraphBadge({ info, onOpen }: { info: CodeGraphInfo | null; onOpen: () => void }) {
  if (!info) return null;
  const title = [info.slotDir && `Stored in ${info.slotDir}`, info.version && `CodeGraph ${info.version}`].filter(Boolean).join("\n");
  const base = "inline-flex h-7 items-center gap-1.5 rounded-lg px-2 text-[13px]";
  switch (info.state) {
    case "ready":
      return (
        <span className={cx(base, "text-faint")} title={title || undefined} data-testid="codegraph-badge">
          <Network className="size-3.5" aria-hidden />
          Code graph
        </span>
      );
    case "indexing":
    case "unknown":
      return (
        <span className={cx(base, "text-faint")} role="status" data-testid="codegraph-badge">
          <Loader2 className="size-3.5 animate-spin" aria-hidden />
          Indexing code graph…
        </span>
      );
    case "notInstalled":
      return (
        <Button variant="ghost" size="sm" icon={<Network className="size-3.5" />} onClick={onOpen}>
          Set up code graph
        </Button>
      );
    case "error":
      return (
        <Button variant="ghost" size="sm" icon={<CircleAlert className="size-3.5 text-warning" />} onClick={onOpen} title={info.message}>
          Code graph unavailable
        </Button>
      );
  }
}

function CopyLine({ label, command }: { label: string; command: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(command);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard blocked: the command is selectable.
    }
  };
  return (
    <div className="flex items-center gap-2">
      <span className="w-20 shrink-0 text-[12px] text-faint">{label}</span>
      <code className="min-w-0 flex-1 truncate rounded-md bg-code px-2 py-1 font-mono text-[12px] text-muted select-all" title={command}>
        {command}
      </code>
      <IconButton label={copied ? `Copied ${label} command` : `Copy ${label} command`} size="sm" onClick={() => void copy()}>
        {copied ? <Check className="size-3.5 text-success" /> : <Copy className="size-3.5" />}
      </IconButton>
    </div>
  );
}

interface SetupProps {
  info: CodeGraphInfo;
  installing: boolean;
  checking: boolean;
  progress: CodeGraphInstallProgress | null;
  error: CmdError | null;
  onInstall: () => void;
  onRecheck: () => void;
  onDismiss: () => void;
}

/** Shown above the composer when the graph needs the user. */
export function CodeGraphSetup({ info, installing, checking, progress, error, onInstall, onRecheck, onDismiss }: SetupProps) {
  const [manual, setManual] = useState(false);
  const failed = info.state === "error";
  if (info.state !== "notInstalled" && !failed) return null;
  return (
    <section aria-labelledby="codegraph-title" className="animate-pop rounded-xl border border-line bg-surface px-3.5 py-3" data-testid="codegraph-setup">
      <div className="flex items-start gap-3">
        {failed ? <CircleAlert className="mt-0.5 size-4 shrink-0 text-warning" aria-hidden /> : <Network className="mt-0.5 size-4 shrink-0 text-accent" aria-hidden />}
        <div className="min-w-0 flex-1">
          <h2 id="codegraph-title" className="text-[14px] font-medium text-fg">
            {failed ? "Code graph unavailable" : "Add a code graph to this project"}
          </h2>
          <p className="mt-0.5 text-[13px] leading-snug text-muted">
            {failed
              ? info.message
              : "CodeGraph indexes this project's code so Sarvam finds the right files in fewer steps. The index is kept in the .sarvam folder on this drive."}
          </p>
        </div>
        <IconButton label="Dismiss" size="sm" onClick={onDismiss}>
          <X className="size-4" />
        </IconButton>
      </div>

      <div className="mt-3 flex flex-wrap items-center gap-2 pl-7">
        {failed ? (
          <Button size="sm" loading={checking} onClick={onRecheck}>
            Try again
          </Button>
        ) : (
          <>
            <Button variant="primary" size="sm" loading={installing} disabled={checking} onClick={onInstall}>
              {installing ? "Installing…" : "Install CodeGraph"}
            </Button>
            <Button size="sm" loading={checking} disabled={installing} onClick={onRecheck}>
              Check again
            </Button>
            {installing && (
              <span role="status" className="text-[12px] text-faint tabular-nums">
                {progressText(progress)}
              </span>
            )}
          </>
        )}
      </div>

      {error && (
        <p role="alert" className="mt-2 pl-7 text-[13px] text-danger">
          {error.message}
        </p>
      )}

      {!failed && (
        <div className="mt-2 pl-7">
          <button
            type="button"
            aria-expanded={manual}
            onClick={() => setManual((m) => !m)}
            className="inline-flex items-center gap-1 rounded-md text-[12px] text-faint transition-colors duration-150 hover:text-fg"
          >
            <ChevronRight className={cx("size-3.5 transition-transform duration-150", manual && "rotate-90")} aria-hidden />
            Install it yourself
          </button>
          {manual && (
            <div className="mt-2 flex flex-col gap-1.5">
              {INSTALL_COMMANDS.map((c) => (
                <CopyLine key={c.label} {...c} />
              ))}
              <p className="text-[12px] text-faint">Run one in a terminal, then choose Check again.</p>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
