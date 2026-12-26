import {
  Blocks,
  Brain,
  Check,
  Database,
  FolderClosed,
  FolderPlus,
  KeyRound,
  MessageSquare,
  PanelLeft,
  Palette,
  Plug,
  Search,
  Sparkles,
  SquarePen,
  SquareTerminal,
  UserRound,
} from "lucide-react";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { selectableModels } from "../../lib/reasoning";
import type { ModelInfo, Project, SearchHit, ThreadRow } from "../../types/ipc";
import type { SectionId } from "../settings/SettingsModal";
import { Highlighted } from "../sidebar/Sidebar";
import { cx } from "../ui";

interface Props {
  open: boolean;
  onClose: () => void;
  threads: ThreadRow[];
  projects: Project[];
  models: ModelInfo[];
  currentModel: string;
  /** Model switching is off while a reply is running. */
  streaming: boolean;
  search: (q: string) => Promise<SearchHit[]>;
  onNewChat: (projectId?: string | null) => void;
  onOpenThread: (id: string, messageId?: string | null) => void;
  onOpenFolder: () => void;
  onPickModel: (id: string) => void;
  onOpenSettings: (s: SectionId) => void;
  onToggleSidebar: () => void;
}

interface Item {
  id: string;
  group: "Actions" | "Chats" | "Projects" | "Models" | "Settings";
  label: string;
  detail?: React.ReactNode;
  icon: React.ReactNode;
  keywords?: string;
  checked?: boolean;
  run: () => void;
}

const GROUP_ORDER: Item["group"][] = ["Chats", "Actions", "Projects", "Models", "Settings"];
const SEARCH_DELAY_MS = 150;
const RECENT_CHATS = 6;
const SHORTCUT = typeof navigator !== "undefined" && /Mac/.test(navigator.platform) ? "⌘K" : "Ctrl+K";

const SETTINGS: { id: SectionId; label: string; icon: React.ReactNode; keywords: string }[] = [
  { id: "profile", label: "Profile", icon: <UserRound />, keywords: "name instructions personal" },
  { id: "appearance", label: "Appearance", icon: <Palette />, keywords: "theme dark light font" },
  { id: "models", label: "Models", icon: <Brain />, keywords: "default model reasoning" },
  { id: "api", label: "API key", icon: <KeyRound />, keywords: "key sarvam credential" },
  { id: "computer", label: "Computer", icon: <SquareTerminal />, keywords: "commands sandbox shell scripts" },
  { id: "connectors", label: "Connectors", icon: <Plug />, keywords: "mcp servers tools" },
  { id: "plugins", label: "Plugins", icon: <Blocks />, keywords: "marketplace install" },
  { id: "skills", label: "Skills", icon: <Sparkles />, keywords: "skill instructions" },
  { id: "data", label: "Data", icon: <Database />, keywords: "export delete storage" },
];

/** Every word of the query appears in the text (case-insensitive). */
function matches(q: string, ...text: (string | undefined)[]) {
  const hay = text.filter(Boolean).join(" ").toLowerCase();
  return q
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .every((w) => hay.includes(w));
}

export function CommandPalette(p: Props) {
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const { search } = p;

  useEffect(() => {
    if (p.open) {
      setQuery("");
      setHits([]);
      setActive(0);
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [p.open]);

  useEffect(() => {
    const q = query.trim();
    if (!p.open || q.length < 2) {
      setHits([]);
      return;
    }
    let live = true;
    const t = setTimeout(() => {
      search(q)
        .then((r) => live && setHits(r))
        .catch(() => live && setHits([]));
    }, SEARCH_DELAY_MS);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [query, p.open, search]);

  const items = useMemo(() => {
    const q = query.trim();
    const done = (f: () => void) => () => {
      p.onClose();
      f();
    };
    const out: Item[] = [];

    out.push(
      { id: "a:new", group: "Actions", label: "New chat", icon: <SquarePen />, keywords: "start", run: done(() => p.onNewChat()) },
      { id: "a:project", group: "Actions", label: "Open folder", icon: <FolderPlus />, keywords: "project open folder directory", run: done(p.onOpenFolder) },
      { id: "a:sidebar", group: "Actions", label: "Toggle sidebar", icon: <PanelLeft />, keywords: "hide show collapse", run: done(p.onToggleSidebar) },
    );

    // Chats: title matches, then message matches from full-text search.
    const projectName = new Map(p.projects.map((x) => [x.id, x.name]));
    const chatDetail = (pid: string | null) =>
      pid && projectName.get(pid) ? (
        <span className="flex items-center gap-1">
          <FolderClosed className="size-3" />
          {projectName.get(pid)}
        </span>
      ) : undefined;
    const titleMatches = (q ? p.threads.filter((t) => matches(q, t.title)) : p.threads).slice(0, q ? 20 : RECENT_CHATS);
    const seen = new Set<string>();
    for (const t of titleMatches) {
      seen.add(t.id);
      out.push({ id: `c:${t.id}`, group: "Chats", label: t.title, detail: chatDetail(t.projectId), icon: <MessageSquare />, run: done(() => p.onOpenThread(t.id)) });
    }
    for (const h of hits) {
      if (seen.has(h.threadId)) continue;
      seen.add(h.threadId);
      out.push({
        id: `c:${h.threadId}`,
        group: "Chats",
        label: h.title,
        detail: h.snippet ? <Highlighted text={h.snippet} /> : chatDetail(h.projectId),
        icon: <Search />,
        run: done(() => p.onOpenThread(h.threadId, h.messageId)),
      });
    }

    for (const proj of p.projects) {
      out.push({
        id: `p:${proj.id}`,
        group: "Projects",
        label: `New chat in ${proj.name}`,
        icon: <FolderClosed />,
        keywords: `project ${proj.name}`,
        run: done(() => p.onNewChat(proj.id)),
      });
    }

    if (!p.streaming) {
      for (const m of selectableModels(p.models)) {
        out.push({
          id: `m:${m.id}`,
          group: "Models",
          label: `Use ${m.displayName}`,
          icon: <Brain />,
          keywords: `model switch ${m.id}`,
          checked: m.id === p.currentModel,
          run: done(() => p.onPickModel(m.id)),
        });
      }
    }

    for (const s of SETTINGS) {
      out.push({
        id: `s:${s.id}`,
        group: "Settings",
        label: `Settings: ${s.label}`,
        icon: s.icon,
        keywords: s.keywords,
        run: done(() => p.onOpenSettings(s.id)),
      });
    }

    // Empty query: actions, recent chats and projects. Typing searches everything, chats first.
    const filtered = q
      ? out.filter((i) => i.group === "Chats" || matches(q, i.label, i.keywords))
      : out.filter((i) => i.group !== "Models" && i.group !== "Settings");
    const order = q ? GROUP_ORDER : (["Actions", "Chats", "Projects"] as Item["group"][]);
    return order.flatMap((g) => filtered.filter((i) => i.group === g));
  }, [query, hits, p]);

  useEffect(() => setActive(0), [query]);
  const clamped = Math.min(active, Math.max(0, items.length - 1));

  useLayoutEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-index="${clamped}"]`)?.scrollIntoView?.({ block: "nearest" });
  }, [clamped]);

  if (!p.open) return null;

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => (items.length ? (Math.min(a, items.length - 1) + 1) % items.length : 0));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => (items.length ? (Math.min(a, items.length - 1) - 1 + items.length) % items.length : 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      items[clamped]?.run();
    } else if (e.key === "Escape") {
      e.preventDefault();
      p.onClose();
    }
  };

  return (
    <div className="animate-fade fixed inset-0 z-50 flex items-start justify-center bg-overlay px-6 pt-[12vh]" onMouseDown={(e) => e.target === e.currentTarget && p.onClose()}>
      <div role="dialog" aria-modal="true" aria-label="Quick open" className="animate-pop flex max-h-[min(560px,76vh)] w-[min(620px,100%)] flex-col overflow-hidden rounded-2xl border border-line bg-modal shadow-modal">
        <div className="flex h-12 shrink-0 items-center gap-2.5 border-b border-line px-4">
          <Search className="size-4 shrink-0 text-faint" />
          <input
            ref={inputRef}
            role="combobox"
            aria-expanded="true"
            aria-controls="palette-list"
            aria-activedescendant={items[clamped] ? `palette-${clamped}` : undefined}
            aria-label="Search chats, projects, models and settings"
            placeholder="Search chats, projects, models and settings"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={onKeyDown}
            className="h-full min-w-0 flex-1 bg-transparent text-[15px] text-fg outline-none placeholder:text-faint"
          />
          <kbd className="rounded-md border border-line px-1.5 py-0.5 font-sans text-[11px] text-faint">Esc</kbd>
        </div>
        <div ref={listRef} id="palette-list" role="listbox" aria-label="Results" className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-1.5">
          {items.length === 0 && <p className="px-3 py-6 text-center text-[13px] text-faint">Nothing matches “{query.trim()}”.</p>}
          {items.map((item, i) => (
            <div key={item.id}>
              {(i === 0 || items[i - 1].group !== item.group) && (
                <div className={cx("px-2.5 pb-1 text-[12px] font-medium text-faint", i === 0 ? "pt-1" : "pt-3")}>
                  {item.group === "Chats" && !query.trim() ? "Recent chats" : item.group}
                </div>
              )}
              <div
                id={`palette-${i}`}
                data-index={i}
                role="option"
                aria-selected={i === clamped}
                onMouseMove={() => i !== clamped && setActive(i)}
                onClick={item.run}
                className={cx(
                  "flex min-h-9 cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-1.5 [&>svg]:size-4 [&>svg]:shrink-0",
                  i === clamped ? "bg-raised text-fg" : "text-muted",
                )}
              >
                <span className="flex size-4 shrink-0 items-center justify-center text-faint [&_svg]:size-4">{item.icon}</span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[14px] text-fg">{item.label}</span>
                  {item.detail && <span className="block truncate text-[12px] text-faint">{item.detail}</span>}
                </span>
                {item.checked && <Check className="size-4 text-accent" />}
              </div>
            </div>
          ))}
        </div>
        <div className="flex h-9 shrink-0 items-center gap-4 border-t border-line px-4 text-[12px] text-faint">
          <span>
            <kbd className="font-sans">↑</kbd> <kbd className="font-sans">↓</kbd> to move
          </span>
          <span>
            <kbd className="font-sans">Enter</kbd> to choose
          </span>
          <span className="ml-auto">{SHORTCUT} to open or close</span>
        </div>
      </div>
    </div>
  );
}
