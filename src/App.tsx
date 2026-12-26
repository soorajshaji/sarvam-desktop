import { Eye } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ArtifactDrawer } from "./components/artifacts/ArtifactDrawer";
import { ChatPane } from "./components/chat/ChatPane";
import type { CodeBlockInfo } from "./components/chat/Markdown";
import { CommandPalette } from "./components/palette/CommandPalette";
import { ProjectDialog } from "./components/projects/ProjectDialog";
import { SettingsModal, type SectionId } from "./components/settings/SettingsModal";
import { ModelSelector } from "./components/sidebar/ModelSelector";
import { ModeSelector, type Approval, type Mode } from "./components/chat/ModeSelector";
import { Studio, tauriApi } from "sarvam-studio";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Sidebar } from "./components/sidebar/Sidebar";
import { liveItem, useChatStream } from "./hooks/useChatStream";
import { useCodeGraph } from "./hooks/useCodeGraph";
import { CodeGraphBadge, CodeGraphSetup } from "./components/codegraph/CodeGraph";
import { useFileDrop } from "./hooks/useFileDrop";
import { useModels } from "./hooks/useModels";
import { useProjects } from "./hooks/useProjects";
import { useSettings } from "./hooks/useSettings";
import { useThreads } from "./hooks/useThreads";
import { api } from "./lib/api";
import { asArtifact, type Artifact } from "./lib/artifacts";
import { coerceReasoning, selectableModels } from "./lib/reasoning";
import { buildTranscript, type TranscriptItem } from "./lib/transcript";
import { toCmdError, type AttachmentInfo, type CmdError, type FileChange, type KeyStatus, type MessageRow, type Project, type ProjectPatch } from "./types/ipc";

const SIDEBAR_KEY = "sarvam.sidebarCollapsed";

/** The user message shown while it is being stored. */
interface Pending {
  text: string;
  attachments: AttachmentInfo[];
}

const MODE_KEY = "sarvam.mode";
const VIEW_KEY = "sarvam.view";
const studioApi = tauriApi(invoke, listen);
const APPROVAL_KEY = "sarvam.approval";

const loadServers = () => api.getMcpStatus().then((s) => s.servers);

export default function App() {
  const threads = useThreads();
  const projects = useProjects();
  const { settings, loaded: settingsLoaded, update: updateSettings } = useSettings();
  const [keyStatus, setKeyStatus] = useState<KeyStatus | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [section, setSection] = useState<SectionId>("profile");
  const [collapsed, setCollapsed] = useState(() => localStorage.getItem(SIDEBAR_KEY) === "1");
  const [appError, setAppError] = useState<CmdError | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  /** Project whose settings dialog is open. */
  const [projectDialog, setProjectDialog] = useState<Project | null>(null);
  const { models, error: modelsError, reload: reloadModels } = useModels(!!keyStatus?.hasKey);
  const files = useFileDrop(api, !settingsOpen && !projectDialog && !paletteOpen);

  const openSettings = useCallback((s?: SectionId) => {
    if (s) setSection(s);
    setSettingsOpen(true);
  }, []);

  // Open Settings on the API key page when no key is configured.
  useEffect(() => {
    api
      .getKeySource()
      .then((s) => {
        setKeyStatus(s);
        if (!s.hasKey) openSettings("api");
      })
      .catch((e) => setAppError(toCmdError(e)));
  }, [openSettings]);

  useEffect(() => {
    localStorage.setItem(SIDEBAR_KEY, collapsed ? "1" : "0");
  }, [collapsed]);

  const [threadId, setThreadId] = useState<string | null>(null);
  /** Project of the new chat being composed (no thread yet). */
  const [newChatProjectId, setNewChatProjectId] = useState<string | null>(null);
  const [rows, setRows] = useState<MessageRow[]>([]);
  const [pending, setPending] = useState<Pending | null>(null);
  const [focusMessageId, setFocusMessageId] = useState<string | null>(null);
  const [model, setModel] = useState("");
  const [reasoning, setReasoning] = useState("default");
  const [view, setView] = useState<"chat" | "studio">(() => (localStorage.getItem(VIEW_KEY) === "studio" ? "studio" : "chat"));
  useEffect(() => localStorage.setItem(VIEW_KEY, view), [view]);
  const [mode, setMode] = useState<Mode>(() => (localStorage.getItem(MODE_KEY) === "plan" ? "plan" : "edit"));
  const [approval, setApproval] = useState<Approval>(() => {
    const a = localStorage.getItem(APPROVAL_KEY);
    return a === "supervised" || a === "auto" ? a : "accept_edits";
  });
  useEffect(() => localStorage.setItem(MODE_KEY, mode), [mode]);
  useEffect(() => localStorage.setItem(APPROVAL_KEY, approval), [approval]);
  const lastPrompt = useRef<string | null>(null);
  const threadIdRef = useRef(threadId);
  threadIdRef.current = threadId;

  const [fileChanges, setFileChanges] = useState<FileChange[]>([]);

  const loadMessages = useCallback(async (id: string | null) => {
    if (!id) {
      setRows([]);
      setFileChanges([]);
      return;
    }
    try {
      const [r, changes] = await Promise.all([api.getMessages(id), api.listFileChanges(id).catch(() => [])]);
      if (threadIdRef.current === id) {
        setRows(r);
        setFileChanges(changes);
      }
    } catch (e) {
      setAppError(toCmdError(e));
    }
  }, []);

  const undoChanges = useCallback(async (userMessageId: string, force: boolean) => {
    const tid = threadIdRef.current;
    if (!tid) return { restored: [], conflicts: [] };
    const r = await api.undoFileChanges(tid, userMessageId, force);
    const changes = await api.listFileChanges(tid).catch(() => null);
    if (changes && threadIdRef.current === tid) setFileChanges(changes);
    return r;
  }, []);

  const stream = useChatStream({
    onFinished: ({ threadId: tid }) => {
      void (async () => {
        await loadMessages(tid ?? threadIdRef.current);
        setPending(null);
        stream.settle();
        void threads.refresh();
      })();
    },
  });
  const streaming = stream.state.status === "streaming";

  const selectable = useMemo(() => selectableModels(models), [models]);

  /** Model and reasoning for a new chat: the project's default model, else Settings > Models. */
  const applyDefaults = useCallback(
    (projectId: string | null = null) => {
      if (!selectable.length) return;
      const proj = projects.projects.find((p) => p.id === projectId);
      const preferred = proj?.defaultModel && selectable.some((m) => m.id === proj.defaultModel) ? proj.defaultModel : settings.defaults.model;
      const m = selectable.find((x) => x.id === preferred) ?? selectable[0];
      setModel(m.id);
      setReasoning(coerceReasoning(m, settings.defaults.reasoning));
    },
    [selectable, projects.projects, settings.defaults.model, settings.defaults.reasoning],
  );

  // Pick a valid model once the catalogue and settings load.
  useEffect(() => {
    if (settingsLoaded && selectable.length && !selectable.some((m) => m.id === model)) applyDefaults(newChatProjectId);
  }, [settingsLoaded, selectable, model, applyDefaults, newChatProjectId]);
  const currentModel = selectable.find((m) => m.id === model);

  useEffect(() => {
    void loadMessages(threadId);
  }, [threadId, loadMessages]);

  const [artifact, setArtifact] = useState<Artifact | null>(null);
  const closeArtifact = useCallback(() => setArtifact(null), []);

  const selectThread = (id: string, messageId?: string | null) => {
    if (streaming) return;
    setFocusMessageId(messageId ?? null);
    if (id === threadId) return;
    setArtifact(null);
    setThreadId(id);
    setNewChatProjectId(null);
    stream.reset();
    const t = threads.threads.find((x) => x.id === id);
    if (t && selectable.some((m) => m.id === t.model)) {
      setModel(t.model);
      setReasoning((r) => coerceReasoning(selectable.find((m) => m.id === t.model), r));
    }
  };

  const newChat = (projectId: string | null = null) => {
    if (streaming) return;
    setArtifact(null);
    setThreadId(null);
    setRows([]);
    setFocusMessageId(null);
    setNewChatProjectId(projectId);
    stream.reset();
    applyDefaults(projectId);
  };

  const afterRun = async (tid: string | null, fallbackThread: string | null) => {
    if (tid) {
      if (tid !== threadIdRef.current) {
        threadIdRef.current = tid;
        setThreadId(tid);
        setNewChatProjectId(null);
      }
      await loadMessages(tid);
      void threads.refresh();
    } else if (fallbackThread) {
      // The command failed before the run: show what is actually stored.
      await loadMessages(fallbackThread);
    }
    setPending(null);
  };

  const send = async (prompt: string) => {
    if (!model) return;
    const ready = files.files.filter((f) => f.status === "ready" && f.info);
    lastPrompt.current = prompt;
    setAppError(null);
    stream.clearError();
    files.clear();
    setFocusMessageId(null);
    setPending({ text: prompt, attachments: ready.map((f) => f.info!) });
    const tid = await stream.send({
      prompt,
      model,
      reasoning,
      mode,
      approval,
      threadId,
      projectId: newChatProjectId,
      attachmentIds: ready.map((f) => f.info!.id),
    });
    if (!tid) files.restore(ready);
    await afterRun(tid, null);
  };

  /** Replace a sent message (and everything after it) and answer again. */
  const editMessage = async (id: string, text: string) => {
    if (!threadId || streaming || !model) return;
    const idx = rows.findIndex((r) => r.id === id);
    if (idx < 0) return;
    const original = rows[idx];
    lastPrompt.current = text;
    setAppError(null);
    stream.clearError();
    setRows(rows.slice(0, idx));
    setPending({ text, attachments: original.attachments ?? [] });
    const tid = await stream.send({ prompt: text, model, reasoning, mode, approval, threadId, editMessageId: id });
    await afterRun(tid, threadId);
  };

  /** Answer the last message again, optionally with another model. */
  const retryLast = async (modelId: string) => {
    if (!threadId || streaming) return;
    let r = reasoning;
    if (modelId !== model) {
      r = coerceReasoning(selectable.find((m) => m.id === modelId), reasoning);
      setModel(modelId);
      setReasoning(r);
    }
    const lastUser = rows.map((x) => x.role).lastIndexOf("user");
    if (lastUser < 0) return;
    setAppError(null);
    stream.clearError();
    setRows(rows.slice(0, lastUser + 1));
    const tid = await stream.regenerate({ threadId, model: modelId, reasoning: r, mode, approval });
    await afterRun(tid, threadId);
  };

  const saveProject = async (patch: ProjectPatch) => {
    if (projectDialog) await projects.update(projectDialog.id, patch);
  };

  /** Pick a folder; open its project (made on first use) in a new chat. */
  const openFolder = async () => {
    try {
      const p = await api.openProjectFolder();
      if (!p) return;
      await projects.refresh();
      newChat(p.id);
    } catch (e) {
      setAppError(toCmdError(e));
    }
  };

  const deleteProject = async (id: string) => {
    try {
      await projects.remove(id);
      if (newChatProjectId === id) setNewChatProjectId(null);
      await threads.refresh();
    } catch (e) {
      setAppError(toCmdError(e));
    }
  };

  const moveThread = async (id: string, projectId: string | null) => {
    try {
      await api.setThreadProject(id, projectId);
      await threads.refresh();
    } catch (e) {
      setAppError(toCmdError(e));
    }
  };

  // Ctrl+K / Cmd+K opens quick open from anywhere, including the composer.
  const modalOpen = settingsOpen || !!projectDialog;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k") {
        if (modalOpen) return;
        e.preventDefault();
        setPaletteOpen((o) => !o);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [modalOpen]);

  const items: TranscriptItem[] = useMemo(() => {
    const base = buildTranscript(rows);
    if (!pending) return base;
    const last = rows.at(-1);
    const stored = last?.role === "user" && (last.content ?? "") === pending.text;
    return stored ? base : [...base, { kind: "user", id: "pending", text: pending.text, attachments: pending.attachments }];
  }, [rows, pending]);

  const renderCodeActions = useCallback((block: CodeBlockInfo) => {
    const a = asArtifact(block.language, block.code);
    if (!a) return null;
    return (
      <button
        type="button"
        onClick={() => setArtifact(a)}
        className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 font-sans text-[12px] text-accent transition-colors hover:bg-accent-soft"
      >
        <Eye className="size-3.5" />
        Open preview
      </button>
    );
  }, []);

  const clearFocus = useCallback(() => setFocusMessageId(null), []);

  const showLive = stream.state.threadId === null || stream.state.threadId === threadId;
  const live = showLive ? liveItem(stream.state) : null;
  const error = stream.state.error ?? appError ?? (modelsError && !models.length ? modelsError : null);
  const profileName = settings.profile.nickname || settings.profile.fullName;
  const currentThread = threadId ? threads.threads.find((t) => t.id === threadId) : undefined;
  const title = currentThread?.title ?? null;
  const projectId = threadId ? (currentThread?.projectId ?? null) : newChatProjectId;
  const projectName = projects.projects.find((p) => p.id === projectId)?.name ?? null;
  const projectFolder = projects.projects.find((p) => p.id === projectId)?.folder ?? null;
  // Only projects with a folder get a code graph.
  const graph = useCodeGraph(projectFolder ? projectId : null, projectFolder);
  /** The setup card shows until dismissed; the header badge brings it back. */
  const [graphCardOpen, setGraphCardOpen] = useState(true);

  const pickModel = (id: string) => {
    setModel(id);
    setReasoning((r) => coerceReasoning(selectable.find((m) => m.id === id), r));
  };

  return (
    <div className="flex h-full">
      <Sidebar
        threads={threads.threads}
        projects={projects.projects}
        activeId={threadId}
        newChatProjectId={newChatProjectId}
        collapsed={collapsed}
        profileName={profileName}
        onToggle={() => setCollapsed((c) => !c)}
        onSelect={(id, m) => {
          setView("chat");
          selectThread(id, m);
        }}
        onNew={(pid) => {
          setView("chat");
          newChat(pid ?? null);
        }}
        onDelete={(id) => {
          void threads.remove(id).then(() => {
            if (id === threadId) newChat();
          });
        }}
        onRename={(id, t) => void threads.rename(id, t)}
        onMoveThread={(id, pid) => void moveThread(id, pid)}
        onOpenFolder={() => void openFolder()}
        onEditProject={setProjectDialog}
        onDeleteProject={(id) => void deleteProject(id)}
        onOpenSettings={() => openSettings()}
        onSearch={api.searchChats}
        view={view}
        onView={setView}
      />
      {view === "studio" ? (
        <main className="min-w-0 flex-1">
          <Studio api={studioApi} />
        </main>
      ) : (
      <ChatPane
        items={items}
        live={live}
        streaming={streaming}
        canSend={!!currentModel}
        error={error}
        title={title}
        projectName={projectName}
        headerActions={<CodeGraphBadge info={graph.info} onOpen={() => setGraphCardOpen(true)} />}
        notice={
          graph.info && graphCardOpen ? (
            <CodeGraphSetup
              info={graph.info}
              installing={graph.installing}
              checking={graph.checking}
              progress={graph.progress}
              error={graph.error}
              onInstall={() => void graph.install()}
              onRecheck={() => void graph.recheck()}
              onDismiss={() => setGraphCardOpen(false)}
            />
          ) : null
        }
        greetingName={profileName}
        attachments={files.files}
        onRemoveAttachment={files.remove}
        dragging={files.dragging}
        picker={
          <>
            <ModeSelector mode={mode} approval={approval} disabled={streaming} onModeChange={setMode} onApprovalChange={setApproval} />
            <ModelSelector models={models} model={model} reasoning={reasoning} disabled={streaming} onModelChange={pickModel} onReasoningChange={setReasoning} />
          </>
        }
        onSend={(p) => void send(p)}
        onStop={() => void stream.stop()}
        onRetry={() => lastPrompt.current && void send(lastPrompt.current)}
        onDismissError={() => {
          stream.clearError();
          setAppError(null);
        }}
        onOpenSettings={() => openSettings("api")}
        onToolDecision={(approvalId, allow) => void stream.decide(approvalId, allow)}
        renderCodeActions={renderCodeActions}
        onEditMessage={threadId ? (id, text) => void editMessage(id, text) : undefined}
        retry={threadId && selectable.length ? { models, current: model, onRetry: (id) => void retryLast(id) } : undefined}
        focusMessageId={focusMessageId}
        onFocused={clearFocus}
        fileChanges={fileChanges}
        onUndoChanges={undoChanges}
      />
      )}
      <ArtifactDrawer artifact={artifact} onClose={closeArtifact} loadDocument={api.loadArtifact} />
      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        threads={threads.threads}
        projects={projects.projects}
        models={models}
        currentModel={model}
        streaming={streaming}
        search={api.searchChats}
        onNewChat={(pid) => newChat(pid ?? null)}
        onOpenThread={selectThread}
        onOpenFolder={() => void openFolder()}
        onPickModel={pickModel}
        onOpenSettings={(s) => openSettings(s)}
        onToggleSidebar={() => setCollapsed((c) => !c)}
      />
      {projectDialog && (
        <ProjectDialog
          project={projectDialog}
          models={models}
          loadServers={loadServers}
          pickFolder={api.pickFolder}
          onSave={saveProject}
          onClose={() => setProjectDialog(null)}
        />
      )}
      <SettingsModal
        open={settingsOpen}
        section={section}
        onSection={setSection}
        onClose={() => setSettingsOpen(false)}
        api={api}
        keyStatus={keyStatus}
        onKeyChanged={(s) => {
          setKeyStatus(s);
          setAppError(null);
          stream.clearError();
          if (s.hasKey) void reloadModels(true);
        }}
        settings={settings}
        update={updateSettings}
        models={models}
        onChatsChanged={() => {
          newChat();
          void threads.refresh();
        }}
      />
    </div>
  );
}
