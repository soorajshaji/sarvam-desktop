import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { DEFAULT_SETTINGS, toCmdError, type AppSettings, type CmdError } from "../types/ipc";

/** Put theme, font size and chat font on <html> so tokens switch. */
export function applyAppearance(a: AppSettings["appearance"], prefersDark: boolean) {
  const root = document.documentElement;
  root.dataset.theme = a.theme === "system" ? (prefersDark ? "dark" : "light") : a.theme;
  root.dataset.fontSize = a.fontSize;
  root.dataset.chatFont = a.chatFont;
}

/** Settings from `~/.sarvam/settings.json`, saved optimistically. */
export function useSettings() {
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<CmdError | null>(null);
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    api
      .getSettings()
      .then((s) => setSettings({ ...DEFAULT_SETTINGS, ...s }))
      .catch((e) => setError(toCmdError(e)))
      .finally(() => setLoaded(true));
  }, []);

  // Follow the OS theme while set to "system".
  useEffect(() => {
    const mq = window.matchMedia?.("(prefers-color-scheme: dark)");
    const apply = () => applyAppearance(settings.appearance, mq ? mq.matches : true);
    apply();
    mq?.addEventListener?.("change", apply);
    return () => mq?.removeEventListener?.("change", apply);
  }, [settings.appearance]);

  /** Update locally now; persist after a short pause (typing in text fields). */
  const update = useCallback((patch: (s: AppSettings) => AppSettings, delay = 0) => {
    setSettings((prev) => {
      const next = patch(prev);
      if (saveTimer.current) clearTimeout(saveTimer.current);
      saveTimer.current = setTimeout(() => {
        api.saveSettings(next).catch((e) => setError(toCmdError(e)));
      }, delay);
      return next;
    });
  }, []);

  return { settings, loaded, error, update, setSettings };
}
