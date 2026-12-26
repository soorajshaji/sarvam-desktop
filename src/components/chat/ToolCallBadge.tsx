import { Check, ChevronRight, CircleAlert, FilePen, FilePlus, FileText, FolderOpen, Loader2, ShieldQuestion, SquareTerminal, Wrench } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import type { ToolView } from "../../lib/transcript";
import { Button, cx } from "../ui";
import { Markdown } from "./Markdown";

interface Props {
  tool: ToolView;
  onDecision?: (approvalId: string, allow: boolean) => void;
}

const STATE: Record<ToolView["status"], { label: string; icon: React.ReactNode; cls: string }> = {
  awaitingApproval: { label: "Waiting for approval", icon: <ShieldQuestion className="size-3.5" />, cls: "text-warning" },
  running: { label: "Running", icon: <Loader2 className="size-3.5 animate-spin" />, cls: "text-accent" },
  success: { label: "Done", icon: <Check className="size-3.5" />, cls: "text-success" },
  error: { label: "Failed", icon: <CircleAlert className="size-3.5" />, cls: "text-danger" },
};

/** Built-in tools that work on the user's computer. */
export const COMPUTER_TOOLS = ["run_command", "write_file", "read_file", "edit_file"] as const;
type ComputerTool = (typeof COMPUTER_TOOLS)[number];

function pretty(v: unknown): string {
  if (typeof v === "string") return v;
  try {
    return JSON.stringify(v, null, 2);
  } catch {
    return String(v);
  }
}

/** Split `server__tool` into its parts for display. */
function parts(name: string, server?: string) {
  const i = name.indexOf("__");
  if (i > 0) return { server: server ?? name.slice(0, i), tool: name.slice(i + 2) };
  return { server, tool: name };
}

const LANG: Record<string, string> = {
  py: "python",
  ps1: "powershell",
  psm1: "powershell",
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  ts: "typescript",
  sh: "bash",
  bash: "bash",
  bat: "dos",
  cmd: "dos",
  json: "json",
  md: "markdown",
  html: "html",
  css: "css",
  sql: "sql",
  rb: "ruby",
  go: "go",
  rs: "rust",
  java: "java",
  cs: "csharp",
  xml: "xml",
  yaml: "yaml",
  yml: "yaml",
  r: "r",
  php: "php",
};

const SHELL_LANG = typeof navigator !== "undefined" && navigator.platform.startsWith("Win") ? "powershell" : "bash";
const baseName = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;
const langFor = (path: string) => LANG[path.split(".").pop()?.toLowerCase() ?? ""] ?? "text";

/** A fenced code block that survives backticks in the code. */
function CodeBlock({ code, lang }: { code: string; lang: string }) {
  const longest = Math.max(0, ...(code.match(/`+/g) ?? []).map((m) => m.length));
  const fence = "`".repeat(Math.max(3, longest + 1));
  return (
    <div className="[&_.prose-chat>div]:my-0">
      <Markdown text={`${fence}${lang}\n${code}\n${fence}`} />
    </div>
  );
}

export function FileActions({ path }: { path: string }) {
  const [error, setError] = useState<string | null>(null);
  const run = (f: (p: string) => Promise<void>) => () => {
    setError(null);
    f(path).catch((e: unknown) => setError(e && typeof e === "object" && "message" in e ? String((e as { message: unknown }).message) : String(e)));
  };
  return (
    <span className="flex shrink-0 items-center gap-1">
      <Button size="sm" variant="ghost" icon={<FileText className="size-3.5" />} onClick={run(api.openInEditor)}>
        Open in editor
      </Button>
      <Button size="sm" variant="ghost" icon={<FolderOpen className="size-3.5" />} onClick={run(api.revealPath)}>
        Show in folder
      </Button>
      {error && <span className="text-[12px] text-danger">{error}</span>}
    </span>
  );
}

function OutputBlock({ text, live }: { text: string; live?: boolean }) {
  const ref = useRef<HTMLPreElement>(null);
  // Follow live output like a terminal.
  useLayoutEffect(() => {
    if (live && ref.current) ref.current.scrollTop = ref.current.scrollHeight;
  }, [text, live]);
  return (
    <pre ref={ref} data-testid="tool-output" className="max-h-72 overflow-auto rounded-lg bg-code p-2.5 font-mono text-[12px] whitespace-pre-wrap text-muted">
      {text || (live ? "Waiting for output…" : "(no output)")}
    </pre>
  );
}

const label = (s: string) => <div className="mb-1 text-[11px] font-medium text-faint">{s}</div>;

function argStr(args: unknown, key: string): string {
  const v = args && typeof args === "object" ? (args as Record<string, unknown>)[key] : undefined;
  return typeof v === "string" ? v : "";
}

function computerTitle(tool: ComputerTool, args: unknown) {
  const path = argStr(args, "path");
  switch (tool) {
    case "run_command":
      return argStr(args, "description") || "Ran a command";
    case "write_file":
      return `Write ${baseName(path)}`;
    case "read_file":
      return `Read ${baseName(path)}`;
    case "edit_file":
      return `Edit ${baseName(path)}`;
  }
}

const ICON: Record<ComputerTool, React.ReactNode> = {
  run_command: <SquareTerminal className="size-3.5" />,
  write_file: <FilePlus className="size-3.5" />,
  read_file: <FileText className="size-3.5" />,
  edit_file: <FilePen className="size-3.5" />,
};

/** `Full output saved to: <path>` in a command result. */
export function fullOutputPath(output: string | undefined): string | null {
  const m = output?.match(/Full output saved to: (.+)$/m);
  return m ? m[1].trim() : null;
}

function ComputerBody({ tool, name }: { tool: ToolView; name: ComputerTool }) {
  const path = argStr(tool.args, "path");
  const done = tool.status === "success";
  const running = tool.status === "running";
  if (name === "run_command") {
    const cwd = argStr(tool.args, "cwd");
    const full = fullOutputPath(tool.output);
    const shown = tool.output ?? tool.liveOutput;
    return (
      <>
        <div>
          {label(cwd ? `Command · in ${cwd}` : "Command")}
          <CodeBlock code={argStr(tool.args, "command")} lang={SHELL_LANG} />
        </div>
        {(shown !== undefined || running) && (
          <div>
            <div className="mb-1 flex items-center gap-2">
              <span className="flex-1 text-[11px] font-medium text-faint">{running ? "Output (live)" : "Output"}</span>
              {full && <FileActions path={full} />}
            </div>
            <OutputBlock text={tool.output ?? tool.liveOutput ?? ""} live={running} />
          </div>
        )}
      </>
    );
  }
  const header = (
    <div className="flex min-h-7 items-center gap-2">
      <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-muted" title={path}>
        {path}
      </span>
      {done && name !== "read_file" && <FileActions path={path} />}
    </div>
  );
  if (name === "write_file") {
    return (
      <>
        {header}
        <CodeBlock code={argStr(tool.args, "content")} lang={langFor(path)} />
        {tool.output !== undefined && <OutputBlock text={tool.output} />}
      </>
    );
  }
  if (name === "edit_file") {
    return (
      <>
        {header}
        <div>
          {label("Find")}
          <CodeBlock code={argStr(tool.args, "old_text")} lang={langFor(path)} />
        </div>
        <div>
          {label("Replace with")}
          <CodeBlock code={argStr(tool.args, "new_text")} lang={langFor(path)} />
        </div>
        {tool.output !== undefined && <OutputBlock text={tool.output} />}
      </>
    );
  }
  return (
    <>
      {header}
      {tool.output !== undefined && <OutputBlock text={tool.output} />}
    </>
  );
}

/** One tool call: compact row that expands to show input and output. */
export function ToolCallBadge({ tool, onDecision }: Props) {
  const computer = (COMPUTER_TOOLS as readonly string[]).includes(tool.name) ? (tool.name as ComputerTool) : null;
  const awaiting = tool.status === "awaitingApproval" && tool.approvalId;
  // Commands open while they run or wait for approval, so the user sees what runs.
  const autoOpen = !!awaiting || (computer === "run_command" && tool.status === "running");
  const [userOpen, setUserOpen] = useState<boolean | null>(null);
  const open = userOpen ?? autoOpen;
  const s = STATE[tool.status];
  const { server, tool: toolName } = parts(tool.name, tool.server);

  return (
    <div
      data-testid="tool-badge"
      data-status={tool.status}
      className={cx("my-2 overflow-hidden rounded-xl border bg-surface", awaiting ? "border-warning/40" : "border-line")}
    >
      <button type="button" aria-expanded={open} onClick={() => setUserOpen(!open)} className="flex h-10 w-full items-center gap-2.5 px-3 text-left">
        <span className="flex size-6 items-center justify-center rounded-md bg-raised text-muted">{computer ? ICON[computer] : <Wrench className="size-3.5" />}</span>
        <span className="min-w-0 flex-1 truncate text-[13px]">
          <span className="text-fg">{computer ? computerTitle(computer, tool.args) : toolName}</span>
          {computer ? <span className="text-faint"> · Computer</span> : server && <span className="text-faint"> · {server}</span>}
        </span>
        <span className={cx("inline-flex items-center gap-1 text-[12px]", s.cls)}>
          {s.icon}
          {s.label}
        </span>
        <ChevronRight className={cx("size-3.5 text-faint transition-transform duration-200", open && "rotate-90")} />
      </button>
      {open && (
        <div className="animate-fade space-y-3 border-t border-line px-3 py-3">
          {computer ? (
            <ComputerBody tool={tool} name={computer} />
          ) : (
            <>
              <div>
                {label("Input")}
                <pre className="max-h-48 overflow-auto rounded-lg bg-code p-2.5 font-mono text-[12px] whitespace-pre-wrap text-muted">{pretty(tool.args)}</pre>
              </div>
              {tool.output !== undefined && (
                <div>
                  {label("Output")}
                  <OutputBlock text={tool.output} />
                </div>
              )}
            </>
          )}
        </div>
      )}
      {awaiting && onDecision && (
        <div className="flex items-center gap-2 border-t border-line bg-warning-soft px-3 py-2.5">
          <p className="flex-1 text-[13px] text-fg">
            {tool.reason ? <span className="font-medium">{tool.reason}. </span> : null}
            {computer === "run_command" ? "Allow Sarvam to run this command?" : computer ? "Allow this file change?" : "Allow Sarvam to run this tool?"}
          </p>
          <Button variant="ghost" size="sm" onClick={() => onDecision(tool.approvalId!, false)}>
            Deny
          </Button>
          <Button variant="primary" size="sm" onClick={() => onDecision(tool.approvalId!, true)}>
            Allow
          </Button>
        </div>
      )}
    </div>
  );
}
