import { ChevronRight, FileJson, Import, Plug, Plus, RotateCw, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type { Api } from "../../lib/api";
import { toCmdError, type McpServerInfo, type McpStatus } from "../../types/ipc";
import { Badge, Button, Empty, Toggle, cx, inputClass } from "../ui";

type McpApi = Pick<
  Api,
  "getMcpStatus" | "reloadMcp" | "openMcpConfig" | "importClaudeConfig" | "addMcpServer" | "removeMcpServer" | "setMcpServerEnabled" | "setToolAutoApprove"
>;

const STATE: Record<McpServerInfo["status"]["state"], { label: string; tone: "success" | "accent" | "danger" | "neutral" }> = {
  connected: { label: "Connected", tone: "success" },
  starting: { label: "Starting", tone: "accent" },
  failed: { label: "Failed", tone: "danger" },
  disabled: { label: "Off", tone: "neutral" },
};

/** Split a command line into args, honoring double quotes. */
export function splitArgs(s: string): string[] {
  const out: string[] = [];
  const re = /"([^"]*)"|(\S+)/g;
  for (const m of s.matchAll(re)) out.push(m[1] ?? m[2]);
  return out;
}

function AddServerForm({ api, onDone }: { api: McpApi; onDone: (s: McpStatus | null, err?: string) => void }) {
  const [name, setName] = useState("");
  const [command, setCommand] = useState("");
  const [env, setEnv] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async () => {
    const parts = splitArgs(command.trim());
    if (!name.trim() || parts.length === 0) return;
    const envMap: Record<string, string> = {};
    for (const line of env.split("\n")) {
      const i = line.indexOf("=");
      if (i > 0) envMap[line.slice(0, i).trim()] = line.slice(i + 1).trim();
    }
    setBusy(true);
    setError(null);
    try {
      onDone(await api.addMcpServer({ name: name.trim(), command: parts[0], args: parts.slice(1), env: envMap }));
    } catch (e) {
      setError(toCmdError(e).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      className="animate-pop mb-4 space-y-3 rounded-xl border border-line bg-surface p-4"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      <div className="grid grid-cols-[120px_1fr] items-center gap-x-3 gap-y-2.5">
        <label htmlFor="srv-name" className="text-[13px] text-muted">
          Name
        </label>
        <input id="srv-name" className={inputClass} placeholder="filesystem" value={name} onChange={(e) => setName(e.target.value)} />
        <label htmlFor="srv-cmd" className="text-[13px] text-muted">
          Command
        </label>
        <input
          id="srv-cmd"
          className={`${inputClass} font-mono`}
          placeholder="npx -y @modelcontextprotocol/server-filesystem C:/Users/me/Documents"
          value={command}
          onChange={(e) => setCommand(e.target.value)}
        />
        <label htmlFor="srv-env" className="self-start pt-1.5 text-[13px] text-muted">
          Environment
        </label>
        <textarea
          id="srv-env"
          rows={2}
          className="w-full resize-y rounded-lg border border-line bg-surface px-2.5 py-1.5 font-mono text-[12px] text-fg outline-none placeholder:text-faint focus:border-accent"
          placeholder={"KEY=value (one per line, optional)"}
          value={env}
          onChange={(e) => setEnv(e.target.value)}
        />
      </div>
      {error && <p className="text-[13px] text-danger">{error}</p>}
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={() => onDone(null)}>
          Cancel
        </Button>
        <Button type="submit" variant="primary" loading={busy} disabled={!name.trim() || !command.trim()}>
          Add server
        </Button>
      </div>
    </form>
  );
}

function ServerCard({ s, api, onStatus, onError }: { s: McpServerInfo; api: McpApi; onStatus: (st: McpStatus) => void; onError: (m: string) => void }) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const st = STATE[s.status.state];
  const tools = s.status.state === "connected" ? s.status.tools : [];
  const run = async (f: () => Promise<McpStatus>) => {
    setBusy(true);
    try {
      onStatus(await f());
    } catch (e) {
      onError(toCmdError(e).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <li data-testid="mcp-server" data-state={s.status.state} className="overflow-hidden rounded-xl border border-line bg-surface">
      <div className="flex items-center gap-3 px-3.5 py-3">
        <button type="button" aria-expanded={open} aria-label={`Show ${s.name} tools`} onClick={() => setOpen((o) => !o)} className="flex min-w-0 flex-1 items-center gap-3 text-left">
          <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-raised text-muted">
            <Plug className="size-4" />
          </span>
          <span className="min-w-0 flex-1">
            <span className="flex items-center gap-2">
              <span className="truncate text-[14px] font-medium text-fg">{s.name}</span>
              <Badge tone={st.tone}>{st.label}</Badge>
              {s.plugin && <Badge>Plugin</Badge>}
            </span>
            <span className="mt-0.5 block truncate font-mono text-[12px] text-faint" title={s.command}>
              {s.command}
            </span>
          </span>
          {tools.length > 0 && <span className="text-[12px] text-faint tabular-nums">{tools.length} tools</span>}
          <ChevronRight className={cx("size-4 text-faint transition-transform duration-200", open && "rotate-90")} />
        </button>
        <Toggle label={`Enable ${s.name}`} checked={s.status.state !== "disabled"} disabled={busy} onChange={(v) => void run(() => api.setMcpServerEnabled(s.name, v))} />
      </div>
      {open && (
        <div className="animate-fade border-t border-line px-3.5 py-3">
          {s.plugin && <p className="mb-2 text-[12px] text-faint">From plugin {s.plugin}. Plugin servers start off until you turn them on.</p>}
          {s.status.state === "failed" && (
            <pre className="mb-3 max-h-32 overflow-auto rounded-lg bg-danger-soft p-2.5 font-mono text-[12px] whitespace-pre-wrap text-danger">{s.status.error}</pre>
          )}
          {tools.length > 0 ? (
            <ul className="divide-y divide-line">
              {tools.map((t) => {
                const auto = s.autoApprove.includes(t.name);
                return (
                  <li key={t.name} className="flex items-center gap-3 py-2">
                    <span className="min-w-0 flex-1">
                      <span className="block font-mono text-[13px] text-fg">{t.name}</span>
                      {t.description && <span className="block truncate text-[12px] text-faint">{t.description}</span>}
                    </span>
                    <span className="text-[12px] text-faint">{auto ? "Always allow" : "Ask first"}</span>
                    <Toggle label={`Always allow ${t.name}`} checked={auto} disabled={busy} onChange={(v) => void run(() => api.setToolAutoApprove(s.name, t.name, v))} />
                  </li>
                );
              })}
            </ul>
          ) : (
            s.status.state !== "failed" && <p className="text-[13px] text-faint">{s.status.state === "disabled" ? "Turn the server on to see its tools." : "No tools yet."}</p>
          )}
          {!s.plugin && (
            <div className="mt-3 flex justify-end">
              <Button variant="danger" size="sm" icon={<Trash2 className="size-3.5" />} disabled={busy} onClick={() => void run(() => api.removeMcpServer(s.name))}>
                Remove server
              </Button>
            </div>
          )}
        </div>
      )}
    </li>
  );
}

export function ConnectorsSection({ api }: { api: McpApi }) {
  const [status, setStatus] = useState<McpStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [adding, setAdding] = useState(false);
  const [note, setNote] = useState<{ text: string; error?: boolean } | null>(null);

  const refresh = useCallback(async () => {
    try {
      setStatus(await api.getMcpStatus());
    } catch (e) {
      setNote({ text: toCmdError(e).message, error: true });
    }
  }, [api]);

  useEffect(() => {
    void refresh();
  }, [refresh]);
  const starting = status?.servers.some((s) => s.status.state === "starting");
  useEffect(() => {
    if (!starting && !busy) return;
    const t = setInterval(() => void refresh(), 1000);
    return () => clearInterval(t);
  }, [starting, busy, refresh]);

  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setNote(null);
    try {
      await f();
    } catch (e) {
      setNote({ text: toCmdError(e).message, error: true });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div data-testid="mcp-section">
      <p className="mb-4 text-[13px] leading-snug text-faint">
        Connectors are local MCP servers that give Sarvam tools. Each tool asks before it runs unless you set it to always allow. Uses Claude Desktop's{" "}
        <code className="font-mono text-muted">mcpServers</code> format.
      </p>
      <div className="mb-4 flex flex-wrap gap-2">
        <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => setAdding(true)} disabled={adding}>
          Add server
        </Button>
        <Button icon={<RotateCw className="size-3.5" />} loading={busy} onClick={() => void run(async () => setStatus(await api.reloadMcp()))}>
          {busy ? "Working…" : "Reload"}
        </Button>
        <Button icon={<FileJson className="size-3.5" />} onClick={() => void run(() => api.openMcpConfig())}>
          Edit config
        </Button>
        <Button
          icon={<Import className="size-3.5" />}
          onClick={() =>
            void run(async () => {
              const r = await api.importClaudeConfig();
              setStatus(r.status);
              setNote({ text: r.imported.length ? `Imported ${r.imported.join(", ")} from Claude Desktop.` : "Nothing new to import from Claude Desktop." });
            })
          }
        >
          Import from Claude
        </Button>
      </div>
      {adding && (
        <AddServerForm
          api={api}
          onDone={(s) => {
            setAdding(false);
            if (s) setStatus(s);
          }}
        />
      )}
      {note && <p className={cx("mb-3 text-[13px]", note.error ? "text-danger" : "text-muted")}>{note.text}</p>}
      {status?.configError && <p className="mb-3 text-[13px] text-danger">{status.configError}</p>}
      {status && status.servers.length === 0 && !status.configError && !adding && (
        <Empty icon={<Plug className="size-6" />} title="No connectors yet">
          Add a server, import your Claude Desktop config, or install a plugin that ships one.
        </Empty>
      )}
      <ul className="space-y-2">
        {status?.servers.map((s) => (
          <ServerCard key={s.name} s={s} api={api} onStatus={setStatus} onError={(m) => setNote({ text: m, error: true })} />
        ))}
      </ul>
      {status && (
        <p className="mt-4 truncate text-[12px] text-faint" title={status.configPath}>
          Config: <span className="font-mono">{status.configPath}</span>
        </p>
      )}
    </div>
  );
}
