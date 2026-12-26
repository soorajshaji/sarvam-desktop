import {
  ArrowLeft,
  Check,
  ChevronRight,
  Ellipsis,
  FolderClosed,
  FolderInput,
  FolderOpen,
  FolderPlus,
  PanelLeft,
  Pencil,
  Plus,
  Search,
  Settings2,
  SquarePen,
  Workflow,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { MARK_END, MARK_START, type Project, type SearchHit, type ThreadRow } from "../../types/ipc";
import { Avatar, IconButton, cx, useDismiss } from "../ui";

interface Props {
  threads: ThreadRow[];
  projects: Project[];
  activeId: string | null;
  /** Project of the open new chat (highlights its "New chat" row). */
  newChatProjectId?: string | null;
  collapsed: boolean;
  profileName: string;
  onToggle: () => void;
  /** Open a chat; `messageId` scrolls to a search hit. */
  onSelect: (id: string, messageId?: string | null) => void;
  /** New chat, optionally inside a project. */
  onNew: (projectId?: string | null) => void;
  onDelete: (id: string) => void;
  onRename: (id: string, title: string) => void;
  onMoveThread: (id: string, projectId: string | null) => void;
  onOpenFolder: () => void;
  onEditProject: (p: Project) => void;
  onDeleteProject: (id: string) => void;
  onOpenSettings: () => void;
  /** Full-text search over titles and messages. */
  onSearch: (query: string) => Promise<SearchHit[]>;
  /** Chat or the Studio team builder. */
  view?: "chat" | "studio";
  onView?: (v: "chat" | "studio") => void;
}

const SEARCH_DELAY_MS = 150;

function Wordmark() {
  return (
    <span className="flex items-center gap-2 text-[17px] font-semibold tracking-[-0.01em] text-fg">
      <svg viewBox="0 0 24 24" className="size-5 text-accent" aria-hidden>
        <path
          fill="currentColor"
          d="M12 2.5c.6 0 1 .4 1.1 1l.6 4.1a4 4 0 0 0 3.3 3.3l4.1.6a1.1 1.1 0 0 1 0 2.2l-4.1.6a4 4 0 0 0-3.3 3.3l-.6 4.1a1.1 1.1 0 0 1-2.2 0l-.6-4.1a4 4 0 0 0-3.3-3.3l-4.1-.6a1.1 1.1 0 0 1 0-2.2l4.1-.6a4 4 0 0 0 3.3-3.3l.6-4.1c.1-.6.5-1 1.1-1Z"
        />
      </svg>
      Sarvam
    </span>
  );
}

function NavItem({ icon, label, onClick, active }: { icon: React.ReactNode; label: string; onClick: () => void; active?: boolean }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cx(
        "flex h-8 w-full items-center gap-2.5 rounded-lg px-2 text-[14px] transition-colors duration-150",
        active ? "bg-raised text-fg" : "text-muted hover:bg-raised hover:text-fg",
      )}
    >
      <span className="flex size-5 items-center justify-center">{icon}</span>
      {label}
    </button>
  );
}

/** Snippet text with search matches highlighted (markers come from the backend). */
export function Highlighted({ text }: { text: string }) {
  const parts: React.ReactNode[] = [];
  let rest = text;
  let k = 0;
  while (rest) {
    const s = rest.indexOf(MARK_START);
    if (s < 0) {
      parts.push(rest);
      break;
    }
    if (s > 0) parts.push(rest.slice(0, s));
    const e = rest.indexOf(MARK_END, s);
    const end = e < 0 ? rest.length : e;
    parts.push(
      <mark key={k++} className="rounded-sm bg-accent-soft px-0.5 text-fg">
        {rest.slice(s + 1, end)}
      </mark>,
    );
    rest = e < 0 ? "" : rest.slice(e + 1);
  }
  return <>{parts}</>;
}

/** Row buttons appear on hover or keyboard focus. A plain wrapper is used
 *  because IconButton's own `inline-flex` would override `hidden`. */
const rowActions = "shrink-0 items-center group-hover:flex group-focus-within:flex";

const menuItem = "flex h-8 w-full items-center gap-2 rounded-lg px-2 text-[13px] text-fg hover:bg-raised";

function ThreadItem({
  t,
  active,
  projects,
  indent,
  onSelect,
  onDelete,
  onRename,
  onMove,
}: {
  t: ThreadRow;
  active: boolean;
  projects: Project[];
  indent?: boolean;
  onSelect: () => void;
  onDelete: () => void;
  onRename: (title: string) => void;
  onMove: (projectId: string | null) => void;
}) {
  const [menu, setMenu] = useState<null | "main" | "move">(null);
  const [editing, setEditing] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [draft, setDraft] = useState(t.title);
  const ref = useDismiss(!!menu, () => {
    setMenu(null);
    setConfirm(false);
  });
  const commit = () => {
    if (draft.trim() && draft.trim() !== t.title) onRename(draft.trim());
    setEditing(false);
  };

  if (editing) {
    return (
      <input
        autoFocus
        aria-label="Chat title"
        className={cx("h-8 w-full rounded-lg border border-accent bg-surface px-2 text-[14px] text-fg outline-none", indent && "pl-7")}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit();
          if (e.key === "Escape") setEditing(false);
        }}
      />
    );
  }
  return (
    <div
      data-testid="thread-item"
      ref={ref}
      role="listitem"
      className={cx(
        "group relative flex h-8 items-center rounded-lg transition-colors duration-150",
        active ? "bg-raised" : "hover:bg-raised",
        menu && "bg-raised",
      )}
    >
      <button
        type="button"
        onClick={onSelect}
        onDoubleClick={() => setEditing(true)}
        title={t.title}
        aria-current={active ? "page" : undefined}
        className={cx(
          "min-w-0 flex-1 truncate px-2 text-left text-[14px]",
          indent && "pl-8",
          active ? "text-fg" : "text-muted group-hover:text-fg",
        )}
      >
        {t.title}
      </button>
      <span className={cx(rowActions, menu ? "flex" : "hidden")}>
        <IconButton label="Chat options" size="sm" onClick={() => setMenu((m) => (m ? null : "main"))} className="mr-0.5 size-6 hover:bg-transparent">
          <Ellipsis className="size-4" />
        </IconButton>
      </span>
      {menu === "main" && (
        <div role="menu" className="animate-pop absolute top-8 right-0 z-30 w-48 rounded-xl border border-line bg-modal p-1 shadow-pop">
          <button
            role="menuitem"
            type="button"
            className={menuItem}
            onClick={() => {
              setMenu(null);
              setDraft(t.title);
              setEditing(true);
            }}
          >
            <Pencil className="size-3.5 text-muted" /> Rename
          </button>
          <button role="menuitem" type="button" className={menuItem} onClick={() => setMenu("move")}>
            <FolderInput className="size-3.5 text-muted" />
            <span className="flex-1 text-left">Move to project</span>
            <ChevronRight className="size-3.5 text-faint" />
          </button>
          <button
            role="menuitem"
            type="button"
            className="flex h-8 w-full items-center gap-2 rounded-lg px-2 text-[13px] text-danger hover:bg-danger-soft"
            onClick={() => (confirm ? (setMenu(null), onDelete()) : setConfirm(true))}
          >
            <Trash2 className="size-3.5" /> {confirm ? "Click again to delete" : "Delete"}
          </button>
        </div>
      )}
      {menu === "move" && (
        <div
          role="menu"
          aria-label="Move to project"
          className="animate-pop absolute top-8 right-0 z-30 flex max-h-72 w-56 flex-col rounded-xl border border-line bg-modal p-1 shadow-pop"
        >
          <button type="button" className={cx(menuItem, "shrink-0 text-muted")} onClick={() => setMenu("main")}>
            <ArrowLeft className="size-3.5" /> Move to project
          </button>
          <div className="mx-1 my-1 shrink-0 border-t border-line" />
          <div className="min-h-0 flex-1 overflow-y-auto">
            {projects.length === 0 && <p className="px-2 py-1.5 text-[13px] text-faint">No projects yet.</p>}
            {projects.map((p) => (
              <button
                key={p.id}
                role="menuitemradio"
                aria-checked={t.projectId === p.id}
                type="button"
                className={menuItem}
                onClick={() => {
                  setMenu(null);
                  if (t.projectId !== p.id) onMove(p.id);
                }}
              >
                <FolderClosed className="size-3.5 shrink-0 text-muted" />
                <span className="min-w-0 flex-1 truncate text-left">{p.name}</span>
                {t.projectId === p.id && <Check className="size-3.5 text-accent" />}
              </button>
            ))}
          </div>
          {t.projectId && (
            <>
              <div className="mx-1 my-1 shrink-0 border-t border-line" />
              <button
                role="menuitem"
                type="button"
                className={cx(menuItem, "shrink-0")}
                onClick={() => {
                  setMenu(null);
                  onMove(null);
                }}
              >
                <X className="size-3.5 text-muted" /> Remove from project
              </button>
            </>
          )}
        </div>
      )}
    </div>
  );
}

function ProjectItem({
  p,
  open,
  count,
  onToggle,
  onNew,
  onEdit,
  onDelete,
}: {
  p: Project;
  open: boolean;
  count: number;
  onToggle: () => void;
  onNew: () => void;
  onEdit: () => void;
  onDelete: () => void;
}) {
  const [menu, setMenu] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const ref = useDismiss(menu, () => {
    setMenu(false);
    setConfirm(false);
  });
  return (
    <div ref={ref} className={cx("group relative flex h-8 items-center rounded-lg transition-colors duration-150 hover:bg-raised", menu && "bg-raised")}>
      <button
        type="button"
        aria-expanded={open}
        onClick={onToggle}
        title={p.folder ?? p.name}
        className="flex min-w-0 flex-1 items-center gap-2 px-2 text-left text-[14px] text-muted group-hover:text-fg"
      >
        {open ? <FolderOpen className="size-4 shrink-0" /> : <FolderClosed className="size-4 shrink-0" />}
        <span className="min-w-0 flex-1 truncate">{p.name}</span>
        {!open && count > 0 && (
          <span className={cx("text-[12px] text-faint tabular-nums group-hover:hidden group-focus-within:hidden", menu && "hidden")}>{count}</span>
        )}
      </button>
      <span className={cx(rowActions, menu ? "flex" : "hidden")}>
        <IconButton label={`New chat in ${p.name}`} size="sm" onClick={onNew} className="size-6 hover:bg-transparent">
          <Plus className="size-4" />
        </IconButton>
        <IconButton label="Project options" size="sm" onClick={() => setMenu((m) => !m)} className="mr-0.5 size-6 hover:bg-transparent">
          <Ellipsis className="size-4" />
        </IconButton>
      </span>
      {menu && (
        <div role="menu" className="animate-pop absolute top-8 right-0 z-30 w-48 rounded-xl border border-line bg-modal p-1 shadow-pop">
          <button role="menuitem" type="button" className={menuItem} onClick={() => (setMenu(false), onNew())}>
            <SquarePen className="size-3.5 text-muted" /> New chat
          </button>
          <button role="menuitem" type="button" className={menuItem} onClick={() => (setMenu(false), onEdit())}>
            <Settings2 className="size-3.5 text-muted" /> Project settings
          </button>
          <button
            role="menuitem"
            type="button"
            title="Chats in this project move to Recents"
            className="flex h-8 w-full items-center gap-2 rounded-lg px-2 text-[13px] text-danger hover:bg-danger-soft"
            onClick={() => (confirm ? (setMenu(false), onDelete()) : setConfirm(true))}
          >
            <Trash2 className="size-3.5" /> {confirm ? "Click again to delete" : "Delete project"}
          </button>
        </div>
      )}
    </div>
  );
}

function SearchResults({
  query,
  hits,
  loading,
  activeId,
  projects,
  onOpen,
}: {
  query: string;
  hits: SearchHit[] | null;
  loading: boolean;
  activeId: string | null;
  projects: Project[];
  onOpen: (h: SearchHit) => void;
}) {
  const names = useMemo(() => new Map(projects.map((p) => [p.id, p.name])), [projects]);
  if (!hits) return <p className="px-2 py-2 text-[13px] text-faint">{loading ? "Searching…" : ""}</p>;
  if (hits.length === 0) return <p className="px-2 py-2 text-[13px] text-faint">No chats match “{query}”.</p>;
  return (
    <>
      {hits.map((h) => (
        <button
          key={h.threadId}
          type="button"
          role="listitem"
          onClick={() => onOpen(h)}
          className={cx(
            "block w-full rounded-lg px-2 py-1.5 text-left transition-colors duration-150 hover:bg-raised",
            h.threadId === activeId && "bg-raised",
          )}
        >
          <span className="flex items-center gap-1.5">
            <span className="min-w-0 flex-1 truncate text-[14px] text-fg">{h.title}</span>
            {h.projectId && names.get(h.projectId) && (
              <span className="flex max-w-[45%] shrink-0 items-center gap-1 text-[11.5px] text-faint">
                <FolderClosed className="size-3 shrink-0" />
                <span className="truncate">{names.get(h.projectId)}</span>
              </span>
            )}
          </span>
          {h.snippet && (
            <span className="mt-0.5 line-clamp-2 text-[12.5px] leading-snug text-faint">
              <Highlighted text={h.snippet} />
            </span>
          )}
        </button>
      ))}
    </>
  );
}

export function Sidebar(p: Props) {
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set());
  const searchRef = useRef<HTMLInputElement>(null);
  const onSearch = p.onSearch;

  // Debounced full-text search; stale responses are ignored.
  useEffect(() => {
    const q = query.trim();
    if (!q) {
      setHits(null);
      setLoading(false);
      return;
    }
    let live = true;
    setLoading(true);
    const t = setTimeout(() => {
      onSearch(q)
        .then((r) => live && setHits(r))
        .catch(() => live && setHits([]))
        .finally(() => live && setLoading(false));
    }, SEARCH_DELAY_MS);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [query, onSearch]);

  // Open the project that holds the active chat.
  const activeProject = p.threads.find((t) => t.id === p.activeId)?.projectId ?? p.newChatProjectId ?? null;
  useEffect(() => {
    if (activeProject) setExpanded((s) => (s.has(activeProject) ? s : new Set(s).add(activeProject)));
  }, [activeProject]);

  const projectIds = useMemo(() => new Set(p.projects.map((x) => x.id)), [p.projects]);
  const byProject = useMemo(() => {
    const m = new Map<string, ThreadRow[]>();
    for (const t of p.threads) {
      if (t.projectId && projectIds.has(t.projectId)) m.set(t.projectId, [...(m.get(t.projectId) ?? []), t]);
    }
    return m;
  }, [p.threads, projectIds]);
  const recents = useMemo(() => p.threads.filter((t) => !t.projectId || !projectIds.has(t.projectId)), [p.threads, projectIds]);

  const closeSearch = () => {
    setSearching(false);
    setQuery("");
  };
  const toggle = (id: string) =>
    setExpanded((s) => {
      const n = new Set(s);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });

  const thread = (t: ThreadRow, indent = false) => (
    <ThreadItem
      key={t.id}
      t={t}
      active={t.id === p.activeId}
      projects={p.projects}
      indent={indent}
      onSelect={() => p.onSelect(t.id)}
      onDelete={() => p.onDelete(t.id)}
      onRename={(title) => p.onRename(t.id, title)}
      onMove={(pid) => p.onMoveThread(t.id, pid)}
    />
  );

  if (p.collapsed) {
    return (
      <aside className="flex h-full w-14 shrink-0 flex-col items-center gap-1 border-r border-line bg-sidebar py-3">
        <IconButton label="Open sidebar" onClick={p.onToggle}>
          <PanelLeft className="size-[18px]" />
        </IconButton>
        <IconButton label="New chat" onClick={() => p.onNew()}>
          <SquarePen className="size-[18px]" />
        </IconButton>
        {p.onView && (
          <IconButton label={p.view === "studio" ? "Back to chat" : "Open Studio"} onClick={() => p.onView!(p.view === "studio" ? "chat" : "studio")}>
            <Workflow className="size-[18px]" />
          </IconButton>
        )}
        <div className="flex-1" />
        <button type="button" aria-label="Settings" title="Settings" onClick={p.onOpenSettings} className="rounded-full">
          <Avatar name={p.profileName} />
        </button>
      </aside>
    );
  }

  const q = query.trim();
  return (
    <aside className="flex h-full w-[264px] shrink-0 flex-col border-r border-line bg-sidebar">
      <div className="flex h-14 items-center justify-between px-3 pl-4">
        <Wordmark />
        <IconButton label="Close sidebar" onClick={p.onToggle}>
          <PanelLeft className="size-[18px]" />
        </IconButton>
      </div>

      {p.onView && (
        <div role="group" aria-label="Workspace" className="mx-2 mb-2 grid grid-cols-2 gap-1 rounded-lg bg-raised p-0.5">
          {(["chat", "studio"] as const).map((v) => (
            <button
              key={v}
              type="button"
              aria-pressed={(p.view ?? "chat") === v}
              onClick={() => p.onView!(v)}
              className={
                (p.view ?? "chat") === v
                  ? "h-7 rounded-md bg-surface text-[13px] text-fg shadow-pop"
                  : "h-7 rounded-md text-[13px] text-faint hover:text-fg"
              }
            >
              {v === "chat" ? "Chat" : "Studio"}
            </button>
          ))}
        </div>
      )}
      <nav className="space-y-0.5 px-2" aria-label="Main">
        <NavItem icon={<SquarePen className="size-[17px]" />} label="New chat" onClick={() => p.onNew()} />
        {searching ? (
          <div className="relative">
            <Search className="pointer-events-none absolute top-2 left-2.5 size-4 text-faint" />
            <input
              ref={searchRef}
              autoFocus
              aria-label="Search chats"
              placeholder="Search chats and messages"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === "Escape" && closeSearch()}
              className="h-8 w-full rounded-lg border border-line bg-surface pr-8 pl-8 text-[14px] text-fg outline-none placeholder:text-faint focus:border-accent"
            />
            <IconButton label="Close search" size="sm" className="absolute top-0.5 right-0.5 size-7" onClick={closeSearch}>
              <X className="size-3.5" />
            </IconButton>
          </div>
        ) : (
          <NavItem icon={<Search className="size-[17px]" />} label="Search" onClick={() => setSearching(true)} />
        )}
      </nav>

      <div className="mt-4 min-h-0 flex-1 overflow-y-auto px-2 pb-3">
        {q ? (
          <>
            <div className="px-2 pb-1.5 text-[12px] font-medium text-faint">Results</div>
            <div role="list" aria-label="Search results" className="space-y-px">
              <SearchResults
                query={q}
                hits={hits}
                loading={loading}
                activeId={p.activeId}
                projects={p.projects}
                onOpen={(h) => p.onSelect(h.threadId, h.messageId)}
              />
            </div>
          </>
        ) : (
          <>
            <div className="flex h-7 items-center justify-between pr-0.5 pl-2">
              <span className="text-[12px] font-medium text-faint">Projects</span>
              <IconButton label="Open folder" size="sm" className="size-6" onClick={p.onOpenFolder}>
                <FolderPlus className="size-3.5" />
              </IconButton>
            </div>
            <div className="mb-4 space-y-px" aria-label="Projects">
              {p.projects.length === 0 && (
                <button
                  type="button"
                  onClick={p.onOpenFolder}
                  className="block w-full rounded-lg px-2 py-1.5 text-left text-[13px] leading-snug text-faint hover:bg-raised hover:text-muted"
                >
                  Open a folder to work in it. Chats in a project run their commands there.
                </button>
              )}
              {p.projects.map((proj) => {
                const open = expanded.has(proj.id);
                const chats = byProject.get(proj.id) ?? [];
                return (
                  <div key={proj.id}>
                    <ProjectItem
                      p={proj}
                      open={open}
                      count={chats.length}
                      onToggle={() => toggle(proj.id)}
                      onNew={() => p.onNew(proj.id)}
                      onEdit={() => p.onEditProject(proj)}
                      onDelete={() => p.onDeleteProject(proj.id)}
                    />
                    {open && (
                      <div role="list" aria-label={`Chats in ${proj.name}`} className="space-y-px">
                        {chats.map((t) => thread(t, true))}
                        {chats.length === 0 && (
                          <button
                            type="button"
                            onClick={() => p.onNew(proj.id)}
                            className={cx(
                              "flex h-8 w-full items-center gap-2 rounded-lg pl-8 text-left text-[13px] text-faint hover:bg-raised hover:text-muted",
                              !p.activeId && p.newChatProjectId === proj.id && "bg-raised text-muted",
                            )}
                          >
                            Start the first chat
                          </button>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>

            <div className="px-2 pb-1.5 text-[12px] font-medium text-faint">Recents</div>
            <div className="space-y-px" aria-label="Chats" role="list">
              {recents.length === 0 && <p className="px-2 py-2 text-[13px] text-faint">Your chats will show up here.</p>}
              {recents.map((t) => thread(t))}
            </div>
          </>
        )}
      </div>

      <div className="border-t border-line p-2">
        <button
          type="button"
          onClick={p.onOpenSettings}
          className="flex h-11 w-full items-center gap-2.5 rounded-lg px-2 text-left transition-colors duration-150 hover:bg-raised"
        >
          <Avatar name={p.profileName} />
          <span className="min-w-0 flex-1">
            <span className="block truncate text-[14px] text-fg">{p.profileName || "Set up your profile"}</span>
            <span className="block text-[12px] text-faint">Local · Settings</span>
          </span>
        </button>
      </div>
    </aside>
  );
}
