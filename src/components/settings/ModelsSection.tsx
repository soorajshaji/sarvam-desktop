import { reasoningOptions, selectableModels } from "../../lib/reasoning";
import type { AppSettings, ModelInfo } from "../../types/ipc";
import { Row, Section, Select } from "../ui";

interface Props {
  settings: AppSettings;
  update: (patch: (s: AppSettings) => AppSettings, delay?: number) => void;
  models: ModelInfo[];
}

function fmt(n: number | null) {
  if (!n) return "—";
  return n >= 1_000_000 ? `${Math.round(n / 1_048_576)}M tokens` : `${Math.round(n / 1024)}K tokens`;
}

export function ModelsSection({ settings, update, models }: Props) {
  const list = selectableModels(models);
  const d = settings.defaults;
  const current = list.find((m) => m.id === d.model) ?? list[0];
  const efforts = reasoningOptions(current);
  const set = (patch: Partial<AppSettings["defaults"]>) => update((s) => ({ ...s, defaults: { ...s.defaults, ...patch } }));

  return (
    <>
      <Section title="Defaults" help="Used for new chats. You can still switch per message in the composer.">
        <Row label="Default model">
          {list.length ? (
            <Select
              label="Default model"
              value={current?.id ?? ""}
              onChange={(v) => {
                const m = list.find((x) => x.id === v);
                const opts = reasoningOptions(m);
                set({ model: v, reasoning: opts?.some((o) => o.value === d.reasoning) ? d.reasoning : "default" });
              }}
              options={list.map((m) => ({ value: m.id, label: m.displayName }))}
            />
          ) : (
            <span className="text-[13px] text-faint">Add an API key to load models</span>
          )}
        </Row>
        {efforts && (
          <Row label="Default reasoning" help="Higher levels think longer, cost more and reply slower.">
            <Select label="Default reasoning" value={efforts.some((o) => o.value === d.reasoning) ? d.reasoning : "default"} onChange={(v) => set({ reasoning: v })} options={efforts} />
          </Row>
        )}
      </Section>
      {list.length > 0 && (
        <Section title="Available models" help="From Sarvam's model list. Only models that support tools are shown.">
          {list.map((m) => (
            <Row key={m.id} label={m.displayName} help={<span className="font-mono text-[12px]">{m.id}</span>}>
              <span className="text-[13px] text-muted tabular-nums">{fmt(m.contextLength)}</span>
              <span className="w-28 text-right text-[13px] text-faint">{m.reasoning ? `Reasoning: ${m.reasoning.efforts.join(", ")}` : "No reasoning control"}</span>
            </Row>
          ))}
        </Section>
      )}
    </>
  );
}
