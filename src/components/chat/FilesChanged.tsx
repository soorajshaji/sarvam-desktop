import { ChevronRight, FilePen, FilePlus, FileText, FolderOpen, RotateCcw } from "lucide-react";
import { useState } from "react";
import { api } from "../../lib/api";
import { toCmdError, type FileChange, type UndoResult } from "../../types/ipc";
import { Badge, Button, IconButton, cx } from "../ui";

interface Props {
  changes: FileChange[];
  /** Undo this reply's changes; `force` overwrites files changed since. */
  onUndo?: (force: boolean) => Promise<UndoResult>;
  /** Undo is off while a reply is running. */
  busy?: boolean;
}

interface Row {
  path: string;
  /** `created` if the reply made the file, else `modified`. */
  action: FileChange["action"];
  undone: boolean;
}

/** One row per file: several edits to the same file show once. */
export function rowsFor(changes: FileChange[]): Row[] {
  const rows = new Map<string, Row>();
  for (const c of changes) {
    const r = rows.get(c.path);
    if (r) r.undone = r.undone && c.undone;
    else rows.set(c.path, { path: c.path, action: c.action, undone: c.undone });
  }
  return [...rows.values()];
}

const split = (p: string) => {
  const i = Math.max(p.lastIndexOf("\\"), p.lastIndexOf("/"));
  return i < 0 ? { name: p, dir: "" } : { name: p.slice(i + 1), dir: p.slice(0, i) };
};

/** Files a reply created or changed, with Open, Show in folder and Undo. */
export function FilesChanged({ changes, onUndo, busy }: Props) {
  const rows = rowsFor(changes);
  const [open, setOpen] = useState(rows.length <= 4);
  const [working, setWorking] = useState(false);
  const [conflicts, setConflicts] = useState<string[] | null>(null);
  const [note, setNote] = useState<{ text: string; error?: boolean } | null>(null);
  if (rows.length === 0) return null;
  const pending = rows.filter((r) => !r.undone);

  const undo = async (force: boolean) => {
    if (!onUndo) return;
    setWorking(true);
    setNote(null);
    try {
      const r = await onUndo(force);
      if (r.conflicts.length) {
        setConflicts(r.conflicts);
      } else {
        setConflicts(null);
        setNote({ text: `Undid changes to ${r.restored.length} file${r.restored.length === 1 ? "" : "s"}.` });
      }
    } catch (e) {
      setNote({ text: toCmdError(e).message, error: true });
    } finally {
      setWorking(false);
    }
  };

  const act = (f: (p: string) => Promise<void>, p: string) => () => {
    setNote(null);
    f(p).catch((e: unknown) => setNote({ text: toCmdError(e).message, error: true }));
  };

  return (
    <div data-testid="files-changed" className="mt-3 overflow-hidden rounded-xl border border-line bg-surface">
      <div className="flex h-10 items-center gap-2 pr-1.5 pl-3">
        <button type="button" aria-expanded={open} onClick={() => setOpen((o) => !o)} className="flex min-w-0 flex-1 items-center gap-2 text-left">
          <ChevronRight className={cx("size-3.5 text-faint transition-transform duration-200", open && "rotate-90")} />
          <span className="text-[13px] text-fg">
            {rows.length} file{rows.length === 1 ? "" : "s"} changed
          </span>
          {pending.length === 0 && <span className="text-[12px] text-faint">· undone</span>}
        </button>
        {onUndo && pending.length > 0 && (
          <Button size="sm" variant="ghost" icon={<RotateCcw className="size-3.5" />} loading={working} disabled={busy} onClick={() => void undo(false)}>
            Undo changes
          </Button>
        )}
      </div>
      {conflicts && (
        <div role="alert" className="flex items-start gap-3 border-t border-line bg-warning-soft px-3 py-2.5">
          <p className="min-w-0 flex-1 text-[13px] leading-snug text-fg">
            {conflicts.length === 1 ? "This file was" : "These files were"} changed after Sarvam edited {conflicts.length === 1 ? "it" : "them"}:{" "}
            <span className="font-mono text-[12px] break-all">{conflicts.map((c) => split(c).name).join(", ")}</span>. Undoing will lose those later changes.
          </p>
          <Button size="sm" variant="ghost" onClick={() => setConflicts(null)}>
            Keep
          </Button>
          <Button size="sm" variant="danger" loading={working} onClick={() => void undo(true)}>
            Undo anyway
          </Button>
        </div>
      )}
      {open && (
        <ul className="divide-y divide-line border-t border-line">
          {rows.map((r) => {
            const { name, dir } = split(r.path);
            return (
              <li key={r.path} className="group/row flex min-h-10 items-center gap-2.5 px-3 py-1.5">
                <span className="text-muted">{r.action === "created" ? <FilePlus className="size-4" /> : <FilePen className="size-4" />}</span>
                <span className="min-w-0 flex-1" title={r.path}>
                  <span className={cx("block truncate text-[13px]", r.undone ? "text-faint line-through" : "text-fg")}>{name}</span>
                  {dir && <span className="block truncate font-mono text-[11.5px] text-faint">{dir}</span>}
                </span>
                <Badge tone={r.undone ? "neutral" : r.action === "created" ? "success" : "accent"}>
                  {r.undone ? "Undone" : r.action === "created" ? "New" : "Edited"}
                </Badge>
                {!(r.undone && r.action === "created") && (
                  <span className="flex items-center">
                    <IconButton label={`Open ${name} in editor`} size="sm" onClick={act(api.openInEditor, r.path)}>
                      <FileText className="size-3.5" />
                    </IconButton>
                    <IconButton label={`Show ${name} in folder`} size="sm" onClick={act(api.revealPath, r.path)}>
                      <FolderOpen className="size-3.5" />
                    </IconButton>
                  </span>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {note && <p className={cx("border-t border-line px-3 py-2 text-[12.5px]", note.error ? "text-danger" : "text-muted")}>{note.text}</p>}
      {open && pending.length > 0 && (
        <p className="border-t border-line px-3 py-1.5 text-[11.5px] text-faint">Undo covers files changed with write_file and edit_file, not changes made by commands.</p>
      )}
    </div>
  );
}
