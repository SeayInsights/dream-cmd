import { useEffect, useLayoutEffect, useState } from "react";
import { getConfiguredDataMode } from "../api/client";
import type { PanelId } from "../components/TopBar";
import type { AvailableWorkspaceMode } from "../components/WorkspaceModes";
import type { SessionsClient } from "../components/SessionsPanel/sessions";
import { tauriSessionsClient } from "../components/SessionsPanel/tauriSessions";
import { PLACE_KEY, THEME_KEY } from "./storage";

/** Ask the window to confirm closing while a file in the workspace has unsaved text. */
export function useUnsavedWorkGuard(dirty: boolean): void {
  useEffect(() => {
    if (!dirty) return;
    const onBeforeUnload = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    return () => window.removeEventListener("beforeunload", onBeforeUnload);
  }, [dirty]);
}

/** Remember which screen is open so the next launch comes back to it. */
export function usePersistedPlace(mode: AvailableWorkspaceMode, openTabs: AvailableWorkspaceMode[], modePanels: Record<AvailableWorkspaceMode, PanelId | null>): void {
  useEffect(() => {
    try {
      window.localStorage.setItem(PLACE_KEY, JSON.stringify({ mode, tabs: openTabs, panel: modePanels[mode] }));
    } catch {
      // the open screen lasts for this window when storage is unavailable
    }
  }, [mode, openTabs, modePanels]);
}

/** Apply the theme to the page and remember it. */
export function useTheme(theme: "dark" | "light"): void {
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      window.localStorage.setItem(THEME_KEY, theme);
    } catch {
      // the choice lasts for this window when storage is unavailable
    }
  }, [theme]);
}

/** How many sessions are running or waiting, refreshed every five seconds; undefined until the first answer. */
export function useLiveSessionCount(sessions?: SessionsClient): number | undefined {
  const [count, setCount] = useState<number | undefined>(undefined);
  useEffect(() => {
    if (getConfiguredDataMode() !== "tauri") return;
    const sessionsClient = sessions ?? tauriSessionsClient;
    let alive = true;
    const refresh = () => {
      sessionsClient.list().then(
        (list) => {
          if (!alive) return;
          setCount(list.filter((item) => item.state !== "ended" && item.state !== "suspended").length);
        },
        () => {}
      );
    };
    refresh();
    const timer = window.setInterval(refresh, 5000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [sessions]);
  return count;
}
