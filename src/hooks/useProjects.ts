import { useCallback, useEffect, useState } from "react";
import { api as defaultApi, type Api } from "../lib/api";
import { toCmdError, type CmdError, type Project, type ProjectPatch } from "../types/ipc";

/** Project list + CRUD via Tauri commands. */
export function useProjects(
  api: Pick<Api, "listProjects" | "createProject" | "updateProject" | "deleteProject"> = defaultApi,
) {
  const [projects, setProjects] = useState<Project[]>([]);
  const [error, setError] = useState<CmdError | null>(null);

  const refresh = useCallback(async () => {
    try {
      setProjects(await api.listProjects());
      setError(null);
    } catch (e) {
      setError(toCmdError(e));
    }
  }, [api]);

  const create = useCallback(
    async (patch: ProjectPatch) => {
      const p = await api.createProject(patch);
      await refresh();
      return p;
    },
    [api, refresh],
  );

  const update = useCallback(
    async (id: string, patch: ProjectPatch) => {
      const p = await api.updateProject(id, patch);
      await refresh();
      return p;
    },
    [api, refresh],
  );

  const remove = useCallback(
    async (id: string) => {
      await api.deleteProject(id);
      setProjects((ps) => ps.filter((p) => p.id !== id));
    },
    [api],
  );

  useEffect(() => {
    void refresh();
  }, [refresh]);

  return { projects, error, refresh, create, update, remove };
}
