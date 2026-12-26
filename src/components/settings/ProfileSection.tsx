import type { AppSettings } from "../../types/ipc";
import { Avatar, Row, Section, inputClass } from "../ui";

interface Props {
  settings: AppSettings;
  update: (patch: (s: AppSettings) => AppSettings, delay?: number) => void;
}

export function ProfileSection({ settings, update }: Props) {
  const p = settings.profile;
  const set = (k: keyof AppSettings["profile"], v: string) => update((s) => ({ ...s, profile: { ...s.profile, [k]: v } }), 500);
  const display = p.nickname || p.fullName;
  return (
    <>
      <Section>
        <Row label="Avatar" help="Uses the first letter of your name.">
          <Avatar name={display} size={36} />
        </Row>
        <Row label="Full name" htmlFor="full-name">
          <input id="full-name" className={`${inputClass} w-64`} value={p.fullName} maxLength={100} placeholder="Your name" onChange={(e) => set("fullName", e.target.value)} />
        </Row>
        <Row label="What should Sarvam call you?" htmlFor="nickname" help="Used in greetings and replies.">
          <input id="nickname" className={`${inputClass} w-64`} value={p.nickname} maxLength={100} placeholder="Nickname" onChange={(e) => set("nickname", e.target.value)} />
        </Row>
      </Section>
      <Section
        title="Personal instructions"
        help="Sent at the start of every conversation. Describe how you like answers: language, length, tone, or what you work on."
      >
        <div className="py-3">
          <textarea
            aria-label="Personal instructions"
            className="block min-h-32 w-full resize-y rounded-xl border border-line bg-surface px-3 py-2.5 text-[14px] leading-relaxed text-fg outline-none placeholder:text-faint hover:border-line-strong focus:border-accent"
            placeholder="For example: Reply in Hindi when I write in Hindi. Keep code examples in Rust."
            maxLength={8000}
            value={p.instructions}
            onChange={(e) => set("instructions", e.target.value)}
          />
          <div className="mt-1.5 text-right text-[12px] text-faint tabular-nums">{p.instructions.length} / 8000</div>
        </div>
      </Section>
    </>
  );
}
