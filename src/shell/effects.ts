import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { getConfiguredDataMode } from "../api/client";
import type { PanelId } from "../components/TopBar";
import type { AvailableWorkspaceMode } from "../components/WorkspaceModes";
import type { SessionState, SessionsClient } from "../components/SessionsPanel/sessions";
import { notifyOwner } from "../api/notifyOwner";
import { setUnsavedWork } from "../api/unsavedWork";
import { attentionOf, noticesSince, titleFor, type Attention } from "./attention";
import { tauriSessionsClient } from "../components/SessionsPanel/tauriSessions";
import { PLACE_KEY, THEME_KEY } from "./storage";

/** Ask the window to confirm closing while a file in the workspace has unsaved text. In the desktop app the Rust side asks, because a page's own question does not stop a window from closing. */
export function useUnsavedWorkGuard(dirty: boolean): void {
  useEffect(() => {
    if (getConfiguredDataMode() !== "tauri") return;
    setUnsavedWork(dirty);
    return () => setUnsavedWork(false);
  }, [dirty]);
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

/**
 * What the sessions need from the owner, read every five seconds: how many are working, which wait for an answer.
 * It also puts the waiting count in the window title and, when something newly waits or finishes, asks for a notification
 * (the Rust side shows one only while the window is not in front). Undefined until the first answer.
 */
export function useSessionAttention(sessions?: SessionsClient, notify: (title: string, body: string) => void = notifyOwner): Attention | undefined {
  const [attention, setAttention] = useState<Attention | undefined>(undefined);
  const notifyRef = useRef(notify);
  notifyRef.current = notify;
  useEffect(() => {
    if (getConfiguredDataMode() !== "tauri") return;
    const sessionsClient = sessions ?? tauriSessionsClient;
    let alive = true;
    let before: Map<string, SessionState> | null = null;
    const refresh = () => {
      sessionsClient.list().then(
        (list) => {
          if (!alive) return;
          for (const notice of noticesSince(before, list)) notifyRef.current(notice.title, notice.body);
          before = new Map(list.map((item) => [item.session_id, item.state]));
          setAttention(attentionOf(list));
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
  useEffect(() => {
    document.title = titleFor(attention?.needsYou.length ?? 0);
  }, [attention?.needsYou.length]);
  return attention;
}
