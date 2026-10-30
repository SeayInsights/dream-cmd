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

    const terminal = new XTerm({
      scrollback: scrollback === undefined ? storedScrollback() : resolveScrollback(scrollback),
      cursorBlink: true,
      fontFamily: "'JetBrains Mono', ui-monospace, Consolas, monospace",
      fontSize: 13,
      theme: { background: "#0b0c0f", foreground: "#eef3ee", cursor: "#95f5d0", selectionBackground: "#2b3034" }
    });
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    terminal.open(element);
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
      controller.dispose();
      terminal.dispose();
    };
  }, [client, cwd, scrollback]);

  return <div ref={host} className="terminal-host" style={{ width: "100%", height: "100%", minHeight: 120 }} />;
}
