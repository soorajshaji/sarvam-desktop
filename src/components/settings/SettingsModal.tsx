import { Blocks, Brain, Database, KeyRound, Palette, Plug, Search, Sparkles, SquareTerminal, UserRound, X } from "lucide-react";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import type { Api } from "../../lib/api";
import type { AppSettings, KeyStatus, ModelInfo } from "../../types/ipc";
import { IconButton, cx } from "../ui";
import { ApiKeySection } from "./ApiKeySection";
import { AppearanceSection } from "./AppearanceSection";
import { ComputerSection } from "./ComputerSection";
import { ConnectorsSection } from "./ConnectorsSection";
import { DataSection } from "./DataSection";
import { ModelsSection } from "./ModelsSection";
import { PluginsSection } from "./PluginsSection";
import { ProfileSection } from "./ProfileSection";
import { SkillsSection } from "./SkillsSection";

export type SectionId = "profile" | "appearance" | "models" | "api" | "computer" | "connectors" | "plugins" | "skills" | "data";

interface NavDef {
  id: SectionId;
  label: string;
  icon: ReactNode;
  keywords: string;
  group: number;
}

const NAV: NavDef[] = [
  { id: "profile", label: "Profile", icon: <UserRound />, keywords: "name call instructions personal", group: 0 },
  { id: "appearance", label: "Appearance", icon: <Palette />, keywords: "theme dark light font size serif", group: 0 },
  { id: "models", label: "Models", icon: <Brain />, keywords: "default model reasoning effort", group: 1 },
  { id: "api", label: "API key", icon: <KeyRound />, keywords: "key sarvam credential keychain", group: 1 },
  { id: "computer", label: "Computer", icon: <SquareTerminal />, keywords: "commands sandbox shell powershell scripts approval", group: 2 },
  { id: "connectors", label: "Connectors", icon: <Plug />, keywords: "mcp servers tools connectors approve", group: 2 },
  { id: "plugins", label: "Plugins", icon: <Blocks />, keywords: "plugins marketplace claude install git", group: 2 },
  { id: "skills", label: "Skills", icon: <Sparkles />, keywords: "skills skill.md instructions", group: 2 },
  { id: "data", label: "Data", icon: <Database />, keywords: "export delete chats folder storage", group: 3 },
];

export type SettingsApi = Api;

interface Props {
  open: boolean;
  section: SectionId;
  onSection: (s: SectionId) => void;
  onClose: () => void;
  api: SettingsApi;
  keyStatus: KeyStatus | null;
  onKeyChanged: (s: KeyStatus) => void;
  settings: AppSettings;
  update: (patch: (s: AppSettings) => AppSettings, delay?: number) => void;
  models: ModelInfo[];
  /** Chats were exported or deleted. */
  onChatsChanged: () => void;
}

export function SettingsModal(p: Props) {
  const [query, setQuery] = useState("");
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return q ? NAV.filter((n) => `${n.label} ${n.keywords}`.toLowerCase().includes(q)) : NAV;
  }, [query]);

  useEffect(() => {
    if (!p.open) setQuery("");
  }, [p.open]);

  const canClose = !!p.keyStatus?.hasKey;
  useEffect(() => {
    if (!p.open) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && canClose && p.onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [p.open, canClose, p]);

  if (!p.open) return null;
  const current = NAV.find((n) => n.id === p.section) ?? NAV[0];

  let body: ReactNode;
  switch (current.id) {
    case "profile":
      body = <ProfileSection settings={p.settings} update={p.update} />;
      break;
    case "appearance":
      body = <AppearanceSection settings={p.settings} update={p.update} />;
      break;
    case "models":
      body = <ModelsSection settings={p.settings} update={p.update} models={p.models} />;
      break;
    case "api":
      body = <ApiKeySection status={p.keyStatus} api={p.api} onKeyChanged={p.onKeyChanged} />;
      break;
    case "computer":
      body = <ComputerSection settings={p.settings} update={p.update} />;
      break;
    case "connectors":
      body = <ConnectorsSection api={p.api} />;
      break;
    case "plugins":
      body = <PluginsSection api={p.api} onOpenConnectors={() => p.onSection("connectors")} />;
      break;
    case "skills":
      body = <SkillsSection api={p.api} onOpenPlugins={() => p.onSection("plugins")} />;
      break;
    case "data":
      body = <DataSection api={p.api} onChatsChanged={p.onChatsChanged} />;
      break;
  }

  return (
    <div className="animate-fade fixed inset-0 z-50 flex items-center justify-center bg-overlay p-6" onMouseDown={(e) => e.target === e.currentTarget && canClose && p.onClose()}>
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Settings"
        className="animate-pop flex h-[min(680px,100%)] w-[min(960px,100%)] overflow-hidden rounded-2xl border border-line bg-modal shadow-modal"
      >
        <nav aria-label="Settings sections" className="flex w-[232px] shrink-0 flex-col border-r border-line p-3">
          <div className="mb-1 flex h-9 items-center px-2 text-[16px] font-semibold text-fg">Settings</div>
          <div className="relative mb-3">
            <Search className="pointer-events-none absolute top-2 left-2.5 size-4 text-faint" />
            <input
              aria-label="Search settings"
              placeholder="Search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              className="h-8 w-full rounded-lg border border-line bg-surface pr-2 pl-8 text-[13px] text-fg outline-none placeholder:text-faint focus:border-accent"
            />
          </div>
          <div className="space-y-0.5 overflow-y-auto">
            {shown.map((n, i) => (
              <div key={n.id}>
                {i > 0 && shown[i - 1].group !== n.group && <div className="mx-2 my-2 border-t border-line" />}
                <button
                  type="button"
                  aria-current={n.id === current.id ? "page" : undefined}
                  onClick={() => p.onSection(n.id)}
                  className={cx(
                    "flex h-8 w-full items-center gap-2.5 rounded-lg px-2 text-[14px] transition-colors duration-150 [&_svg]:size-4",
                    n.id === current.id ? "bg-raised text-fg" : "text-muted hover:bg-raised hover:text-fg",
                  )}
                >
                  {n.icon}
                  {n.label}
                </button>
              </div>
            ))}
            {shown.length === 0 && <p className="px-2 py-1 text-[13px] text-faint">No settings match.</p>}
          </div>
        </nav>
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex h-14 shrink-0 items-center justify-between pr-3 pl-8">
            <h2 className="text-[17px] font-semibold text-fg">{current.label}</h2>
            <IconButton label="Close settings" onClick={p.onClose} disabled={!canClose} title={canClose ? "Close" : "Add an API key first"}>
              <X className="size-[18px]" />
            </IconButton>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-8 pt-2 pb-10">{body}</div>
        </div>
      </div>
    </div>
  );
}
