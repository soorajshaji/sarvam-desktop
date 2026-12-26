import { Monitor, Moon, Sun } from "lucide-react";
import type { AppSettings, ChatFont, FontSize, Theme } from "../../types/ipc";
import { Row, Section, Segmented, Toggle, cx } from "../ui";

interface Props {
  settings: AppSettings;
  update: (patch: (s: AppSettings) => AppSettings, delay?: number) => void;
}

function FontCard({ value, current, label, sample, onPick }: { value: ChatFont; current: ChatFont; label: string; sample: string; onPick: (v: ChatFont) => void }) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={value === current}
      onClick={() => onPick(value)}
      className={cx(
        "flex w-28 flex-col items-center gap-1.5 rounded-xl border px-3 py-3 transition-colors duration-150",
        value === current ? "border-accent bg-accent-soft" : "border-line bg-surface hover:border-line-strong",
      )}
    >
      <span className="text-[24px] leading-none text-fg" style={{ fontFamily: sample }}>
        Aa
      </span>
      <span className="text-[12px] text-muted">{label}</span>
    </button>
  );
}

export function AppearanceSection({ settings, update }: Props) {
  const a = settings.appearance;
  const set = <K extends keyof AppSettings["appearance"]>(k: K, v: AppSettings["appearance"][K]) =>
    update((s) => ({ ...s, appearance: { ...s.appearance, [k]: v } }));
  return (
    <Section>
      <Row label="Color mode" help="System follows your Windows setting.">
        <Segmented<Theme>
          label="Color mode"
          value={a.theme}
          onChange={(v) => set("theme", v)}
          options={[
            { value: "light", label: "Light", icon: <Sun className="size-3.5" /> },
            { value: "dark", label: "Dark", icon: <Moon className="size-3.5" /> },
            { value: "system", label: "System", icon: <Monitor className="size-3.5" /> },
          ]}
        />
      </Row>
      <Row label="Chat font" help="The typeface for replies.">
        <div role="radiogroup" aria-label="Chat font" className="flex gap-2">
          <FontCard value="sans" current={a.chatFont} label="Sans" sample="var(--font-sans)" onPick={(v) => set("chatFont", v)} />
          <FontCard value="serif" current={a.chatFont} label="Serif" sample="var(--font-serif)" onPick={(v) => set("chatFont", v)} />
        </div>
      </Row>
      <Row label="Text size" help="Size of messages in the chat.">
        <Segmented<FontSize>
          label="Text size"
          value={a.fontSize}
          onChange={(v) => set("fontSize", v)}
          options={[
            { value: "small", label: "Small" },
            { value: "default", label: "Default" },
            { value: "large", label: "Large" },
          ]}
        />
      </Row>
      <Row label="Desktop notifications" help="When Sarvam is in the background: a reply is ready or failed, or a command needs your approval.">
        <Toggle
          label="Desktop notifications"
          checked={!settings.muteNotifications}
          onChange={(on) => update((s) => ({ ...s, muteNotifications: !on }))}
        />
      </Row>
    </Section>
  );
}
