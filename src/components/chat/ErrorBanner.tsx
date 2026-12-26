import { CircleAlert, X } from "lucide-react";
import { errorCopy } from "../../lib/errors";
import type { CmdError } from "../../types/ipc";
import { Button, IconButton } from "../ui";

interface Props {
  error: CmdError;
  onOpenSettings?: () => void;
  onRetry?: () => void;
  onDismiss?: () => void;
}

export function ErrorBanner({ error, onOpenSettings, onRetry, onDismiss }: Props) {
  const copy = errorCopy(error);
  return (
    <div role="alert" className="animate-pop flex items-start gap-3 rounded-xl border border-danger/30 bg-danger-soft px-3.5 py-3">
      <CircleAlert className="mt-0.5 size-4 shrink-0 text-danger" />
      <div className="min-w-0 flex-1">
        <div className="text-[14px] font-medium text-fg">{copy.title}</div>
        {copy.detail && <div className="mt-0.5 text-[13px] text-muted">{copy.detail}</div>}
      </div>
      {copy.settings && onOpenSettings && (
        <Button size="sm" onClick={onOpenSettings}>
          Open Settings
        </Button>
      )}
      {copy.retry && onRetry && (
        <Button size="sm" onClick={onRetry}>
          Retry
        </Button>
      )}
      {onDismiss && (
        <IconButton label="Dismiss" size="sm" onClick={onDismiss}>
          <X className="size-4" />
        </IconButton>
      )}
    </div>
  );
}
