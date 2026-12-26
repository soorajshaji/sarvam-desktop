import { useCallback, useEffect, useRef, useState } from "react";
import { api as defaultApi, type Api } from "../lib/api";
import { toCmdError, type CmdError, type CodeGraphInfo, type CodeGraphInstallProgress } from "../types/ipc";

/** How often to ask again while the graph is being built. */
export const POLL_MS = 2_000;

type CodeGraphApi = Pick<Api, "getCodeGraphStatus" | "recheckCodeGraph" | "installCodeGraph">;

/** Code graph status of a project's folder, plus install and re-check. */
export function useCodeGraph(projectId: string | null, folder: string | null = null, api: CodeGraphApi = defaultApi) {
  const [info, setInfo] = useState<CodeGraphInfo | null>(null);
  const [installing, setInstalling] = useState(false);
  const [checking, setChecking] = useState(false);
  const [progress, setProgress] = useState<CodeGraphInstallProgress | null>(null);
  const [error, setError] = useState<CmdError | null>(null);
  const current = useRef(projectId);
  current.current = projectId;

  const refresh = useCallback(async () => {
    const id = current.current;
    if (!id) return setInfo(null);
    try {
      const next = await api.getCodeGraphStatus(id);
      if (current.current === id) setInfo(next);
    } catch {
      // Keep the last known state; the next poll tries again.
    }
  }, [api]);

  useEffect(() => {
    setInfo(null);
    setError(null);
    void refresh();
  }, [projectId, folder, refresh]);

  const busy = info?.state === "indexing" || info?.state === "unknown";
  useEffect(() => {
    if (!busy) return;
    const t = setInterval(() => void refresh(), POLL_MS);
    return () => clearInterval(t);
  }, [busy, refresh]);

  const install = useCallback(async () => {
    setInstalling(true);
    setError(null);
    setProgress(null);
    try {
      await api.installCodeGraph(setProgress);
      await refresh();
    } catch (e) {
      setError(toCmdError(e));
    } finally {
      setInstalling(false);
    }
  }, [api, refresh]);

  const recheck = useCallback(async () => {
    setChecking(true);
    setError(null);
    try {
      const r = await api.recheckCodeGraph();
      if (!r.installed)
        setError({ kind: "notFound", message: "CodeGraph wasn't found. If you installed it with npm, restart Sarvam so it sees the updated PATH." });
      await refresh();
    } catch (e) {
      setError(toCmdError(e));
    } finally {
      setChecking(false);
    }
  }, [api, refresh]);

  return { info, installing, checking, progress, error, install, recheck, refresh };
}
