import type { AppSettings } from "../../types/ipc";
import { Badge, Row, Section, Toggle } from "../ui";

interface Props {
  settings: AppSettings;
  update: (patch: (s: AppSettings) => AppSettings, delay?: number) => void;
}

const isWindows = typeof navigator !== "undefined" && navigator.platform.startsWith("Win");

/** How Sarvam's commands run on this computer. */
export function ComputerSection({ settings, update }: Props) {
  return (
    <>
      <Section title="Commands" help="Sarvam runs commands and short scripts to do counting, parsing, converting and file work.">
        <Row
          label={
            <span className="inline-flex items-center gap-2">
              Sandbox commands {!isWindows && <Badge>Windows only</Badge>}
            </span>
          }
          help="Commands can read any file but can only write inside the chat's scratch folder. Changes to your own files then go through file edits you can undo. Installing software won't work, and the network is not blocked."
        >
          <Toggle
            label="Sandbox commands"
            disabled={!isWindows}
            checked={settings.sandboxCommands}
            onChange={(on) => update((s) => ({ ...s, sandboxCommands: on }))}
          />
        </Row>
        <Row
          label="What asks first"
          help="Deleting, moving or renaming files; replacing or changing existing files; installing or removing software; registry and system settings; stopping programs; reading saved passwords or keys; sending data over the network; running hidden or downloaded code; changing what starts automatically or Sarvam's own settings; pushing or rewriting git history; and anything in system folders. In the sandbox, only reading passwords or keys, sending data and running hidden or downloaded code ask. Plan or Edit, and Supervised, Accept file changes or Approve for me, are picked next to the model in the message box."
        />
      </Section>
    </>
  );
}
