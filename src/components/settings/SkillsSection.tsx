import { FolderOpen, Sparkles } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import type { Api } from "../../lib/api";
import { toCmdError, type SkillInfo } from "../../types/ipc";
import { Badge, Button, Empty, Toggle } from "../ui";

type SkillsApi = Pick<Api, "listSkills" | "setSkillEnabled" | "openFolder">;

export function SkillsSection({ api, onOpenPlugins }: { api: SkillsApi; onOpenPlugins: () => void }) {
  const [skills, setSkills] = useState<SkillInfo[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setSkills(await api.listSkills());
    } catch (e) {
      setError(toCmdError(e).message);
    }
  }, [api]);
  useEffect(() => {
    void load();
  }, [load]);

  const toggle = async (id: string, enabled: boolean) => {
    setSkills((s) => s?.map((x) => (x.id === id ? { ...x, enabled } : x)) ?? null);
    try {
      setSkills(await api.setSkillEnabled(id, enabled));
    } catch (e) {
      setError(toCmdError(e).message);
      void load();
    }
  };

  const groups = new Map<string, SkillInfo[]>();
  for (const s of skills ?? []) groups.set(s.source, [...(groups.get(s.source) ?? []), s]);

  return (
    <div data-testid="skills-section">
      <p className="mb-4 text-[13px] leading-snug text-faint">
        Skills are folders with a <code className="font-mono text-muted">SKILL.md</code>. Sarvam sees each enabled skill's name and description, and loads the full
        instructions when a request matches.
      </p>
      <div className="mb-5 flex gap-2">
        <Button icon={<FolderOpen className="size-3.5" />} onClick={() => void api.openFolder("skills").catch((e) => setError(toCmdError(e).message))}>
          Open skills folder
        </Button>
        <Button variant="ghost" onClick={() => void load()}>
          Refresh
        </Button>
        <Button variant="ghost" onClick={onOpenPlugins}>
          Get skills from plugins
        </Button>
      </div>
      {error && <p className="mb-3 text-[13px] text-danger">{error}</p>}
      {skills && skills.length === 0 && (
        <Empty icon={<Sparkles className="size-6" />} title="No skills yet">
          Put a skill folder in ~/.sarvam/skills, or install a plugin that includes skills.
        </Empty>
      )}
      {[...groups.entries()].map(([source, list]) => (
        <section key={source} className="mb-6">
          <h3 className="mb-2 text-[13px] font-medium text-faint">{source === "user" ? "Your skills" : `From ${source}`}</h3>
          <ul className="divide-y divide-line rounded-xl border border-line bg-surface">
            {list.map((s) => (
              <li key={s.id} data-testid="skill" className="flex items-center gap-3 px-3.5 py-3">
                <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-raised text-muted">
                  <Sparkles className="size-4" />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="flex items-center gap-2">
                    <span className="text-[14px] text-fg">{s.name}</span>
                    {s.id !== s.name && <Badge>{s.id.split(":")[0]}</Badge>}
                  </span>
                  <span className="line-clamp-2 text-[12px] leading-snug text-faint">{s.description || "No description"}</span>
                </span>
                <Toggle label={`Enable ${s.name}`} checked={s.enabled} onChange={(v) => void toggle(s.id, v)} />
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
