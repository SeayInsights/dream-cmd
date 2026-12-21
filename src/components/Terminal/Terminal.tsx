import { useEffect, useRef } from "react";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal as XTerm } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import type { PtyClient } from "./ptyClient";
import { tauriPtyClient } from "./tauriPty";
import { TerminalController } from "./TerminalController";
import { readScrollbackSetting, resolveScrollback } from "./terminalSettings";

export interface TerminalProps {
  /** The PTY to connect to. Defaults to the Rust PTY. */
  client?: PtyClient;
  /** Directory to start the shell in. */
  cwd?: string;
  /** Lines of history. Without one, the stored setting, else the default. Always capped. */
  scrollback?: number;
  /** Gives the caller the xterm instance, for embedding and tests. */
  onTerminal?: (terminal: XTerm) => void;
}

function storedScrollback(): number {
  try {
    return readScrollbackSetting(window.localStorage);
  } catch {
    return readScrollbackSetting(undefined);
  }
}

// One terminal: an xterm pane, one PTY session behind it. The session starts when the pane appears and
// ends when it goes away.
export function Terminal({ client = tauriPtyClient, cwd, scrollback, onTerminal }: TerminalProps) {
  const host = useRef<HTMLDivElement>(null);
  const report = useRef(onTerminal);
  report.current = onTerminal;

  useEffect(() => {
    const element = host.current;
    if (!element) return;

    const terminalTheme = () => {
      const css = getComputedStyle(document.documentElement);
      return {
        background: css.getPropertyValue("--ui-canvas").trim(),
        foreground: css.getPropertyValue("--ui-foreground").trim(),
        cursor: css.getPropertyValue("--ui-accent").trim(),
        selectionBackground: css.getPropertyValue("--ui-selection").trim()
      };
    };
    const typography = getComputedStyle(document.documentElement);

    const terminal = new XTerm({
      scrollback: scrollback === undefined ? storedScrollback() : resolveScrollback(scrollback),
      cursorBlink: true,
      fontFamily: typography.getPropertyValue("--ui-font-code").trim() || "monospace",
      fontSize: Number.parseFloat(typography.getPropertyValue("--ui-type-body")) || 13,
      theme: terminalTheme()
    });
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    terminal.open(element);
    const themeObserver = new MutationObserver(() => {
      terminal.options.theme = terminalTheme();
    });
    themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "style"] });
    // A host with no size (inside a hidden panel) is not fitted: it reports its declared "100%" as a size, and fitting to
    // that would shrink the terminal, and the shell behind it, to a few columns. It is fitted when it is shown again.
    const fitIfShown = () => {
      if (element.offsetWidth > 0 && element.offsetHeight > 0) fit.fit();
    };
    fitIfShown();
    report.current?.(terminal);

    const controller = new TerminalController(terminal, client, { cwd });
    void controller.start();

    let watching = true;
    const observer = new ResizeObserver(() => {
      if (watching) fitIfShown();
    });
    observer.observe(element);

    return () => {
      watching = false;
      observer.disconnect();
      themeObserver.disconnect();
      controller.dispose();
      terminal.dispose();
    };
  }, [client, cwd, scrollback]);

  return <div ref={host} className="terminal-host" style={{ width: "100%", height: "100%", minHeight: 120 }} />;
}
