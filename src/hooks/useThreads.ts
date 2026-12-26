import { useCallback, useEffect, useState } from "react";
import { api as defaultApi, type Api } from "../lib/api";
import { toCmdError, type CmdError, type ThreadRow } from "../types/ipc";

/** Thread list + CRUD via Tauri commands. */
export function useThreads(api: Pick<Api, "listThreads" | "deleteThread" | "renameThread"> = defaultApi) {
  const [threads, setThreads] = useState<ThreadRow[]>([]);
  const [error, setError] = useState<CmdError | null>(null);
  const [loading, setLoading] = useState(true);

  const refresh = useCallback(async () => {
    try {
      setThreads(await api.listThreads());
      setError(null);
    } catch (e) {
      setError(toCmdError(e));
    } finally {
      setLoading(false);
    }
  }, [api]);

  const remove = useCallback(
    async (id: string) => {
      await api.deleteThread(id);
      setThreads((ts) => ts.filter((t) => t.id !== id));
    },
    [api],
  );

  const rename = useCallback(
    async (id: string, title: string) => {
      await api.renameThread(id, title);
      await refresh();
    },
    [api, refresh],
  );

  useEffect(() => {
    void refresh();
  }, [refresh]);

  return { threads, error, loading, refresh, remove, rename };
}
