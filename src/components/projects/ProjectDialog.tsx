import { FolderOpen, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { selectableModels } from "../../lib/reasoning";
import { toCmdError, type McpServerInfo, type ModelInfo, type Project, type ProjectPatch } from "../../types/ipc";
import { Button, IconButton, Segmented, Select, Toggle, inputClass } from "../ui";

const MAX_NAME = 80;
const MAX_INSTRUCTIONS = 8000;

interface Props {
  project: Project;
  models: ModelInfo[];
  loadServers: () => Promise<McpServerInfo[]>;
  /** System folder picker; null when cancelled. */
  pickFolder: () => Promise<string | null>;
  onSave: (patch: ProjectPatch) => Promise<void>;
  onClose: () => void;
}

function serverState(s: McpServerInfo) {
  switch (s.status.state) {
    case "connected":
      return `${s.status.tools.length} tools`;
    case "starting":
      return "Starting";
    case "failed":
      return "Not connected";
    case "disabled":
      return "Turned off in Connectors";
  }
}

export function ProjectDialog({ project, models, loadServers, pickFolder, onSave, onClose }: Props) {
  const [name, setName] = useState(project.name);
  const [instructions, setInstructions] = useState(project.instructions);
  const [model, setModel] = useState(project.defaultModel ?? "");
  const [limit, setLimit] = useState<"all" | "some">(project.connectors ? "some" : "all");
  const [picked, setPicked] = useState<string[]>(project.connectors ?? []);
  const [folder, setFolder] = useState(project.folder ?? "");
  // No longer edited here (the composer's approvals picker replaced it); kept as is on save.
  const autoRun = project.autoRunCommands;
  const [servers, setServers] = useState<McpServerInfo[] | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const nameRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    nameRef.current?.focus();
    loadServers()
      .then(setServers)
      .catch(() => setServers([]));
  }, [loadServers]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !saving && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, saving]);

  const list = selectableModels(models);
  // Keep a saved model in the list even if it's not available right now.
  const modelOptions = [
    { value: "", label: "Same as Settings" },
    ...list.map((m) => ({ value: m.id, label: m.displayName })),
    ...(model && !list.some((m) => m.id === model) ? [{ value: model, label: `${model} (unavailable)` }] : []),
  ];
  // Servers the project lists that no longer exist still show, so they can be removed.
  const names = [...new Set([...(servers ?? []).map((s) => s.name), ...picked])];

  const save = async () => {
    if (!name.trim()) {
      setError("Give the project a name.");
      nameRef.current?.focus();
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await onSave({
        name: name.trim(),
        instructions,
        defaultModel: model || null,
        connectors: limit === "all" ? null : picked,
        folder: folder.trim() || null,
        autoRunCommands: autoRun,
      });
      onClose();
    } catch (e) {
      setError(toCmdError(e).message);
      setSaving(false);
    }
  };

  return (
    <div className="animate-fade fixed inset-0 z-50 flex items-center justify-center bg-overlay p-6" onMouseDown={(e) => e.target === e.currentTarget && !saving && onClose()}>
      <form
        role="dialog"
        aria-modal="true"
        aria-label="Project settings"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
        className="animate-pop flex max-h-full w-[min(560px,100%)] flex-col overflow-hidden rounded-2xl border border-line bg-modal shadow-modal"
      >
        <div className="flex h-14 shrink-0 items-center justify-between pr-3 pl-6">
          <h2 className="text-[17px] font-semibold text-fg">Project settings</h2>
          <IconButton label="Close" onClick={onClose} disabled={saving}>
            <X className="size-4" />
          </IconButton>
        </div>

        <div className="min-h-0 flex-1 space-y-6 overflow-y-auto px-6 pt-1 pb-6">
          <div>
            <label htmlFor="project-name" className="mb-1.5 block text-[14px] text-fg">
              Name
            </label>
            <input
              id="project-name"
              ref={nameRef}
              value={name}
              maxLength={MAX_NAME}
              onChange={(e) => setName(e.target.value)}
              placeholder="For example: Thesis, Website, Hindi lessons"
              className={inputClass}
            />
          </div>

          <div>
            <label htmlFor="project-instructions" className="block text-[14px] text-fg">
              Instructions
            </label>
            <p className="mt-0.5 mb-1.5 text-[13px] leading-snug text-faint">Sent with every chat in this project, after your personal instructions.</p>
            <textarea
              id="project-instructions"
              value={instructions}
              maxLength={MAX_INSTRUCTIONS}
              onChange={(e) => setInstructions(e.target.value)}
              rows={5}
              placeholder="For example: This is my thesis on monsoon rainfall in Kerala. Use formal English and cite sources."
              className="block w-full resize-y rounded-lg border border-line bg-surface px-2.5 py-2 text-[13px] leading-relaxed text-fg outline-none placeholder:text-faint hover:border-line-strong focus:border-accent"
            />
            <div className="mt-1 text-right text-[12px] text-faint tabular-nums">
              {instructions.length} / {MAX_INSTRUCTIONS}
            </div>
          </div>

          <div>
            <label htmlFor="project-folder" className="block text-[14px] text-fg">
              Working folder
            </label>
            <p className="mt-0.5 mb-1.5 text-[13px] leading-snug text-faint">
              Commands in this project start here. Sarvam can still use other folders by their full path.
            </p>
            <div className="flex items-center gap-2">
              <input
                id="project-folder"
                value={folder}
                readOnly
                placeholder="No folder: commands use a scratch folder"
                className={`${inputClass} font-mono text-muted`}
              />
              <Button
                icon={<FolderOpen className="size-3.5" />}
                onClick={() =>
                  void pickFolder()
                    .then((f) => f && setFolder(f))
                    .catch(() => undefined)
                }
              >
                Change
              </Button>
            </div>
          </div>


          <div className="flex items-center gap-6">
            <div className="min-w-0 flex-1">
              <div className="text-[14px] text-fg">Default model</div>
              <div className="mt-0.5 text-[13px] leading-snug text-faint">Used for new chats in this project.</div>
            </div>
            <div className="w-56 shrink-0">
              <Select label="Default model" value={model} onChange={setModel} options={modelOptions} className="w-full" />
            </div>
          </div>

          <div>
            <div className="flex items-center gap-6">
              <div className="min-w-0 flex-1">
                <div className="text-[14px] text-fg">Connectors</div>
                <div className="mt-0.5 text-[13px] leading-snug text-faint">Which MCP servers chats in this project can use.</div>
              </div>
              <Segmented
                label="Connectors"
                value={limit}
                onChange={setLimit}
                options={[
                  { value: "all", label: "All" },
                  { value: "some", label: "Only selected" },
                ]}
              />
            </div>
            {limit === "some" && (
              <div className="mt-3 divide-y divide-line rounded-xl border border-line">
                {servers === null && <p className="px-3 py-2.5 text-[13px] text-faint">Loading connectors…</p>}
                {servers !== null && names.length === 0 && (
                  <p className="px-3 py-2.5 text-[13px] text-faint">No connectors set up. Add them in Settings, Connectors.</p>
                )}
                {names.map((n) => {
                  const s = servers?.find((x) => x.name === n);
                  return (
                    <div key={n} className="flex items-center gap-3 px-3 py-2">
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-[13px] text-fg">{n}</div>
                        <div className="text-[12px] text-faint">{s ? serverState(s) : "Removed"}</div>
                      </div>
                      <Toggle
                        label={`Use ${n}`}
                        checked={picked.includes(n)}
                        onChange={(on) => setPicked((ps) => (on ? [...ps, n] : ps.filter((x) => x !== n)))}
                      />
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>

        <div className="flex shrink-0 items-center justify-end gap-2 border-t border-line px-6 py-3">
          {error && (
            <p role="alert" className="mr-auto text-[13px] text-danger">
              {error}
            </p>
          )}
          <Button variant="ghost" onClick={onClose} disabled={saving}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" loading={saving}>
            Save
          </Button>
        </div>
      </form>
    </div>
  );
}
