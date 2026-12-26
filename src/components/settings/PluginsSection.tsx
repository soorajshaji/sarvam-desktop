import { Blocks, Download, FolderGit2, Plug, RefreshCw, Search, ShieldAlert, Sparkles, Store, Trash2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import type { Api } from "../../lib/api";
import { toCmdError, type InstalledPlugin, type MarketplaceView, type PluginListing, type PluginsOverview } from "../../types/ipc";
import { Badge, Button, Empty, Toggle, cx, inputClass } from "../ui";

type PluginApi = Pick<
  Api,
  "listPlugins" | "addMarketplace" | "updateMarketplace" | "removeMarketplace" | "installPlugin" | "uninstallPlugin" | "updatePlugin" | "setPluginEnabled"
>;

type Tab = "installed" | "discover" | "marketplaces";

export const SUGGESTED_MARKETPLACES = ["anthropics/claude-plugins-official", "anthropics/skills"];

function Tabs({ tab, onTab, counts }: { tab: Tab; onTab: (t: Tab) => void; counts: Record<Tab, number> }) {
  const items: { id: Tab; label: string }[] = [
    { id: "installed", label: "Installed" },
    { id: "discover", label: "Discover" },
    { id: "marketplaces", label: "Marketplaces" },
  ];
  return (
    <div role="tablist" aria-label="Plugins" className="mb-5 flex gap-5 border-b border-line">
      {items.map((i) => (
        <button
          key={i.id}
          type="button"
          role="tab"
          aria-selected={tab === i.id}
          onClick={() => onTab(i.id)}
          className={cx(
            "-mb-px flex h-9 items-center gap-1.5 border-b-2 text-[14px] transition-colors duration-150",
            tab === i.id ? "border-accent text-fg" : "border-transparent text-muted hover:text-fg",
          )}
        >
          {i.label}
          <span className="text-[12px] text-faint tabular-nums">{counts[i.id]}</span>
        </button>
      ))}
    </div>
  );
}

function Summary({ p, onOpenConnectors }: { p: InstalledPlugin; onOpenConnectors: () => void }) {
  const c = p.components;
  const inert = [
    c.commands.length ? `${c.commands.length} command${c.commands.length > 1 ? "s" : ""}` : null,
    c.agents.length ? `${c.agents.length} agent${c.agents.length > 1 ? "s" : ""}` : null,
    c.hooks ? "hooks" : null,
  ].filter(Boolean);
  return (
    <div className="mt-2.5 flex flex-wrap items-center gap-x-4 gap-y-1 text-[12px] text-faint">
      <span className="inline-flex items-center gap-1">
        <Sparkles className="size-3.5" /> {c.skills.length} skill{c.skills.length === 1 ? "" : "s"}
      </span>
      {c.mcpServers.length > 0 && (
        <button type="button" onClick={onOpenConnectors} className="inline-flex items-center gap-1 text-accent hover:underline">
          <Plug className="size-3.5" /> {c.mcpServers.length} MCP server{c.mcpServers.length > 1 ? "s" : ""} (off until enabled)
        </button>
      )}
      {inert.length > 0 && <span title="Sarvam shows these but does not run them yet">{inert.join(", ")}: not run by Sarvam</span>}
    </div>
  );
}

function InstalledCard({ p, api, busy, act, onOpenConnectors }: { p: InstalledPlugin; api: PluginApi; busy: boolean; act: (f: () => Promise<PluginsOverview>, done?: string) => void; onOpenConnectors: () => void }) {
  return (
    <li data-testid="installed-plugin" className="rounded-xl border border-line bg-surface p-4">
      <div className="flex items-start gap-3">
        <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-raised text-muted">
          <Blocks className="size-[18px]" />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-[14px] font-medium text-fg">{p.name}</span>
            {p.version && <span className="text-[12px] text-faint tabular-nums">v{p.version}</span>}
            <span className="text-[12px] text-faint">@{p.marketplace}</span>
          </div>
          {p.description && <p className="mt-0.5 text-[13px] leading-snug text-muted">{p.description}</p>}
          <Summary p={p} onOpenConnectors={onOpenConnectors} />
        </div>
        <Toggle label={`Enable ${p.name}`} checked={p.enabled} disabled={busy} onChange={(v) => act(() => api.setPluginEnabled(p.id, v))} />
      </div>
      <div className="mt-3 flex justify-end gap-2">
        <Button size="sm" icon={<RefreshCw className="size-3.5" />} disabled={busy} onClick={() => act(() => api.updatePlugin(p.id), `Updated ${p.name}.`)}>
          Update
        </Button>
        <Button size="sm" variant="danger" icon={<Trash2 className="size-3.5" />} disabled={busy} onClick={() => act(() => api.uninstallPlugin(p.id), `Uninstalled ${p.name}.`)}>
          Uninstall
        </Button>
      </div>
    </li>
  );
}

function ListingCard({ l, market, busy, onInstall }: { l: PluginListing; market: string; busy: boolean; onInstall: () => void }) {
  return (
    <li data-testid="plugin-listing" className="flex items-start gap-3 rounded-xl border border-line bg-surface p-4">
      <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-raised text-muted">
        <Blocks className="size-[18px]" />
      </span>
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-[14px] font-medium text-fg">{l.name}</span>
          {l.category && <Badge>{l.category}</Badge>}
        </div>
        {l.description && <p className="mt-0.5 line-clamp-2 text-[13px] leading-snug text-muted">{l.description}</p>}
        <p className="mt-1.5 text-[12px] text-faint">
          {[l.author ? `by ${l.author}` : null, `from ${market}`, l.version ? `v${l.version}` : null].filter(Boolean).join(" · ")}
        </p>
        {l.unsupported && <p className="mt-1 text-[12px] text-warning">{l.unsupported}</p>}
      </div>
      {l.installed ? (
        <Badge tone="success">Installed</Badge>
      ) : (
        <Button size="sm" variant="primary" icon={<Download className="size-3.5" />} disabled={busy || !!l.unsupported} onClick={onInstall}>
          Install
        </Button>
      )}
    </li>
  );
}

function MarketCard({ m, api, busy, act }: { m: MarketplaceView; api: PluginApi; busy: boolean; act: (f: () => Promise<PluginsOverview>, done?: string) => void }) {
  return (
    <li data-testid="marketplace" className="flex items-start gap-3 rounded-xl border border-line bg-surface p-4">
      <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-raised text-muted">
        <Store className="size-[18px]" />
      </span>
      <div className="min-w-0 flex-1">
        <div className="text-[14px] font-medium text-fg">{m.name}</div>
        <div className="truncate font-mono text-[12px] text-faint" title={m.source}>
          {m.source}
        </div>
        {m.description && <p className="mt-1 text-[13px] leading-snug text-muted">{m.description}</p>}
        {m.error ? (
          <p className="mt-1 text-[12px] text-danger">{m.error}</p>
        ) : (
          <p className="mt-1 text-[12px] text-faint">
            {m.plugins.length} plugins{m.owner ? ` · by ${m.owner}` : ""} · updated {new Date(m.lastUpdated).toLocaleDateString()}
          </p>
        )}
      </div>
      <div className="flex gap-1.5">
        <Button size="sm" icon={<RefreshCw className="size-3.5" />} disabled={busy} onClick={() => act(() => api.updateMarketplace(m.name), `Refreshed ${m.name}.`)}>
          Refresh
        </Button>
        <Button size="sm" variant="danger" disabled={busy} onClick={() => act(() => api.removeMarketplace(m.name), `Removed ${m.name} and its plugins.`)}>
          Remove
        </Button>
      </div>
    </li>
  );
}

export function PluginsSection({ api, onOpenConnectors }: { api: PluginApi; onOpenConnectors: () => void }) {
  const [data, setData] = useState<PluginsOverview | null>(null);
  const [tab, setTab] = useState<Tab>("installed");
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState<{ text: string; error?: boolean } | null>(null);
  const [spec, setSpec] = useState("");
  const [query, setQuery] = useState("");

  const load = useCallback(async () => {
    try {
      setData(await api.listPlugins());
    } catch (e) {
      setNote({ text: toCmdError(e).message, error: true });
    }
  }, [api]);
  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (data && data.installed.length === 0 && tab === "installed") setTab(data.marketplaces.length ? "discover" : "marketplaces");
    // Only on first load.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [data === null]);

  const act = async (f: () => Promise<PluginsOverview>, done?: string, key = "op") => {
    setBusy(key);
    setNote(null);
    try {
      setData(await f());
      if (done) setNote({ text: done });
    } catch (e) {
      setNote({ text: toCmdError(e).message, error: true });
    } finally {
      setBusy(null);
    }
  };

  const listings = useMemo(() => {
    const q = query.trim().toLowerCase();
    const all = (data?.marketplaces ?? []).flatMap((m) => m.plugins.map((l) => ({ l, market: m.name })));
    return q
      ? all.filter(({ l }) => `${l.name} ${l.description ?? ""} ${l.category ?? ""} ${l.author ?? ""}`.toLowerCase().includes(q))
      : all;
  }, [data, query]);

  const addMarket = (s: string) =>
    act(async () => {
      const r = await api.addMarketplace(s);
      setSpec("");
      setTab("discover");
      return r;
    }, `Added marketplace ${s}.`, "add");

  const counts: Record<Tab, number> = {
    installed: data?.installed.length ?? 0,
    discover: listings.length,
    marketplaces: data?.marketplaces.length ?? 0,
  };

  return (
    <div data-testid="plugins-section">
      <p className="mb-4 text-[13px] leading-snug text-faint">
        Plugins come from Claude-compatible marketplaces: git repositories with a <code className="font-mono text-muted">.claude-plugin/marketplace.json</code>.
        Sarvam uses a plugin's skills and MCP servers.
      </p>
      <Tabs tab={tab} onTab={setTab} counts={counts} />
      {note && <p className={cx("mb-3 text-[13px]", note.error ? "text-danger" : "text-muted")}>{note.text}</p>}

      {tab === "installed" &&
        (data?.installed.length ? (
          <ul className="space-y-2">
            {data.installed.map((p) => (
              <InstalledCard key={p.id} p={p} api={api} busy={!!busy} act={(f, d) => void act(f, d)} onOpenConnectors={onOpenConnectors} />
            ))}
          </ul>
        ) : (
          <Empty icon={<Blocks className="size-6" />} title="No plugins installed">
            Add a marketplace, then install plugins from Discover.
          </Empty>
        ))}

      {tab === "discover" && (
        <>
          <div className="mb-3 flex items-start gap-2 rounded-xl border border-line bg-surface px-3.5 py-3 text-[13px] text-muted">
            <ShieldAlert className="mt-0.5 size-4 shrink-0 text-warning" />
            <span>Only install plugins you trust. A plugin's MCP servers can run programs on this computer, so they stay off until you turn them on in Connectors.</span>
          </div>
          <div className="relative mb-3">
            <Search className="pointer-events-none absolute top-2 left-2.5 size-4 text-faint" />
            <input aria-label="Search plugins" placeholder="Search plugins" className={`${inputClass} pl-8`} value={query} onChange={(e) => setQuery(e.target.value)} />
          </div>
          {listings.length ? (
            <ul className="space-y-2">
              {listings.map(({ l, market }) => (
                <ListingCard
                  key={`${market}/${l.name}`}
                  l={l}
                  market={market}
                  busy={!!busy}
                  onInstall={() => void act(() => api.installPlugin(l.name, market), `Installed ${l.name}. Its skills are ready to use.`, `install:${l.name}`)}
                />
              ))}
            </ul>
          ) : (
            <Empty icon={<Store className="size-6" />} title={query ? "No plugins match" : "No marketplaces yet"}>
              {query ? "Try another search." : "Add a marketplace in the Marketplaces tab."}
            </Empty>
          )}
          {busy?.startsWith("install:") && <p className="mt-3 text-[13px] text-muted">Installing {busy.slice(8)}…</p>}
        </>
      )}

      {tab === "marketplaces" && (
        <>
          <form
            className="mb-2 flex gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (spec.trim()) void addMarket(spec.trim());
            }}
          >
            <div className="relative flex-1">
              <FolderGit2 className="pointer-events-none absolute top-2 left-2.5 size-4 text-faint" />
              <input
                aria-label="Marketplace source"
                placeholder="owner/repo, a git URL, or a local folder"
                className={`${inputClass} pl-8 font-mono`}
                value={spec}
                onChange={(e) => setSpec(e.target.value)}
              />
            </div>
            <Button type="submit" variant="primary" loading={busy === "add"} disabled={!spec.trim() || !!busy}>
              {busy === "add" ? "Adding…" : "Add"}
            </Button>
          </form>
          <div className="mb-4 flex flex-wrap items-center gap-1.5 text-[12px] text-faint">
            Suggested:
            {SUGGESTED_MARKETPLACES.filter((s) => !data?.marketplaces.some((m) => m.source === s)).map((s) => (
              <button key={s} type="button" disabled={!!busy} onClick={() => void addMarket(s)} className="rounded-md bg-raised px-2 py-0.5 font-mono text-muted hover:text-fg">
                {s}
              </button>
            ))}
          </div>
          {data?.marketplaces.length ? (
            <ul className="space-y-2">
              {data.marketplaces.map((m) => (
                <MarketCard key={m.name} m={m} api={api} busy={!!busy} act={(f, d) => void act(f, d)} />
              ))}
            </ul>
          ) : (
            <Empty icon={<Store className="size-6" />} title="No marketplaces">
              Marketplaces are fetched with git into ~/.sarvam/plugins.
            </Empty>
          )}
        </>
      )}
    </div>
  );
}
