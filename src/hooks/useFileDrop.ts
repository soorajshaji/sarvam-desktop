import { useCallback, useEffect, useRef, useState } from "react";
import type { Api } from "../lib/api";
import { toCmdError, type AttachmentInfo } from "../types/ipc";

export const MAX_FILES = 10;

/** A file in the composer: being read, ready to send, or failed. */
export interface PendingFile {
  key: string;
  name: string;
  status: "reading" | "ready" | "error";
  info?: AttachmentInfo;
  error?: string;
}

const baseName = (p: string) => p.split(/[\\/]/).filter(Boolean).pop() ?? p;
let nextKey = 0;

/**
 * Files dropped on the window. Tauri delivers drops as paths; the backend
 * parses them and keeps the text, so the UI only holds ids.
 */
export function useFileDrop(api: Pick<Api, "readDroppedFiles" | "discardAttachment">, enabled: boolean) {
  const [files, setFiles] = useState<PendingFile[]>([]);
  const [dragging, setDragging] = useState(false);
  const enabledRef = useRef(enabled);
  enabledRef.current = enabled;
  const filesRef = useRef(files);
  filesRef.current = files;

  const addPaths = useCallback(
    async (paths: string[]) => {
      const room = MAX_FILES - filesRef.current.filter((f) => f.status !== "error").length;
      const accepted = paths.slice(0, Math.max(0, room));
      const rejected = paths.slice(accepted.length);
      const entries: PendingFile[] = accepted.map((p) => ({ key: `f${++nextKey}`, name: baseName(p), status: "reading" }));
      const tooMany: PendingFile[] = rejected.map((p) => ({
        key: `f${++nextKey}`,
        name: baseName(p),
        status: "error",
        error: `Attach at most ${MAX_FILES} files per message.`,
      }));
      setFiles((fs) => [...fs, ...entries, ...tooMany]);
      if (!accepted.length) return;
      try {
        const results = await api.readDroppedFiles(accepted);
        setFiles((fs) =>
          fs.map((f) => {
            const i = entries.findIndex((e) => e.key === f.key);
            if (i < 0) return f;
            const r = results[i];
            if (r?.attachment) return { ...f, status: "ready", info: r.attachment, name: r.attachment.name };
            return { ...f, status: "error", error: r?.error ?? "Couldn't read this file." };
          }),
        );
      } catch (e) {
        const msg = toCmdError(e).message;
        setFiles((fs) => fs.map((f) => (entries.some((e) => e.key === f.key) ? { ...f, status: "error", error: msg } : f)));
      }
    },
    [api],
  );

  useEffect(() => {
    if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return;
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    void import("@tauri-apps/api/webview").then(({ getCurrentWebview }) =>
      getCurrentWebview()
        .onDragDropEvent((e) => {
          const p = e.payload;
          if (!enabledRef.current) {
            setDragging(false);
            return;
          }
          if (p.type === "enter" || p.type === "over") setDragging(true);
          else if (p.type === "leave") setDragging(false);
          else if (p.type === "drop") {
            setDragging(false);
            void addPaths(p.paths);
          }
        })
        .then((u) => {
          if (cancelled) u();
          else unlisten = u;
        }),
    );
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [addPaths]);

  const remove = useCallback(
    (key: string) => {
      const f = filesRef.current.find((x) => x.key === key);
      if (f?.info) void api.discardAttachment(f.info.id).catch(() => undefined);
      setFiles((fs) => fs.filter((x) => x.key !== key));
    },
    [api],
  );

  /** After sending: the backend already took the files. */
  const clear = useCallback(() => setFiles([]), []);

  /** Put files back after a failed send (the backend keeps them). */
  const restore = useCallback((saved: PendingFile[]) => setFiles((fs) => [...saved, ...fs]), []);

  return { files, dragging, addPaths, remove, clear, restore };
}
