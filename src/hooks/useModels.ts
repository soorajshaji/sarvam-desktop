import { useCallback, useEffect, useState } from "react";
import { api } from "../lib/api";
import { toCmdError, type CmdError, type ModelInfo } from "../types/ipc";

/** Model catalogue from `list_models` (cached in Rust). */
export function useModels(enabled: boolean) {
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [error, setError] = useState<CmdError | null>(null);

  const load = useCallback(async (refresh = false) => {
    try {
      setModels(await api.listModels(refresh));
      setError(null);
    } catch (e) {
      setError(toCmdError(e));
    }
  }, []);

  useEffect(() => {
    if (enabled) void load();
  }, [enabled, load]);

  return { models, error, reload: load };
}
