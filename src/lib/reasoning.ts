import type { ModelInfo } from "../types/ipc";

export interface ReasoningOption {
  /** Value passed to `send_message` as `reasoning`: "default", "off" or an effort. */
  value: string;
  label: string;
}

const LABELS: Record<string, string> = {
  none: "None",
  low: "Low",
  medium: "Medium",
  high: "High",
  max: "Max",
};

/**
 * Reasoning choices for a model, or `null` when the model has no reasoning
 * control (the dropdown is hidden).
 * - "Default" always first (omits `reasoning_effort`).
 * - One entry per advertised effort.
 * - "Off" (sends `null`) only when `canDisable`; the redundant "none"
 *   effort is folded into it.
 */
export function reasoningOptions(model: ModelInfo | undefined | null): ReasoningOption[] | null {
  const r = model?.reasoning;
  if (!r) return null;
  const def = r.defaultEffort ? `Default (${LABELS[r.defaultEffort] ?? r.defaultEffort})` : "Default";
  const opts: ReasoningOption[] = [{ value: "default", label: def }];
  for (const e of r.efforts) {
    if (r.canDisable && e === "none") continue;
    opts.push({ value: e, label: LABELS[e] ?? e });
  }
  if (r.canDisable) opts.push({ value: "off", label: "Off" });
  return opts;
}

/** Keep the current choice if the new model supports it, else "default". */
export function coerceReasoning(model: ModelInfo | undefined | null, current: string): string {
  const opts = reasoningOptions(model);
  if (!opts) return "default";
  return opts.some((o) => o.value === current) ? current : "default";
}

/** Models shown in the selector: chat models that support tools. */
export function selectableModels(models: ModelInfo[]): ModelInfo[] {
  return models.filter((m) => (m.kind ?? "chat") === "chat" && m.supportsTools);
}
