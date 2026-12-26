import type { CmdError } from "../types/ipc";

export interface ErrorCopy {
  title: string;
  detail?: string;
  /** Show a link to open Settings. */
  settings?: boolean;
  retry?: boolean;
}

/** User-facing copy per error kind. */
export function errorCopy(err: CmdError): ErrorCopy {
  switch (err.kind) {
    case "auth":
      return { title: "Invalid API key", detail: "Sarvam rejected the key (403).", settings: true };
    case "noApiKey":
      return { title: "No API key configured", detail: "Add your Sarvam API key to start chatting.", settings: true };
    case "quota":
      return { title: "Out of credits", detail: "Your Sarvam credit balance is empty (402). Retrying will not help." };
    case "overloaded":
      return { title: "Model busy, try again", detail: "The model is overloaded (503).", retry: true };
    case "rateLimited":
      return { title: "Rate limited", detail: "Too many requests (429). Wait a moment and retry.", retry: true };
    case "notFound":
      return { title: "Model not found", detail: "Pick another model." };
    case "http":
      return { title: "Network error", detail: "Could not reach Sarvam.", retry: true };
    case "storage":
      return { title: "Storage error", detail: err.message };
    default:
      return { title: "Something went wrong", detail: err.message };
  }
}
