// @vitest-environment jsdom
import { StrictMode } from "react";
import { act, cleanup, render, waitFor } from "@testing-library/react";
import type { Terminal as XTerm } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { FakePtyClient } from "./fakePty";
import { Terminal } from "./Terminal";

// xterm asks the page for facts jsdom does not have. These answer "none", so xterm starts and uses its
// plain DOM renderer; nothing here fakes how the terminal behaves once it is running.
beforeAll(() => {
  window.matchMedia ??= ((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addEventListener: () => {},
    removeEventListener: () => {},
    addListener: () => {},
    removeListener: () => {},
    dispatchEvent: () => false
  })) as unknown as typeof window.matchMedia;
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));
const bytes = (s: string) => new TextEncoder().encode(s);
const line = (term: XTerm, y: number) => term.buffer.active.getLine(y)?.translateToString(true) ?? "";

describe("Terminal", () => {
  it("shows an xterm terminal in the page and starts one session when it appears", async () => {
    const client = new FakePtyClient();
    const { container } = render(<Terminal client={client} />);
    await settle();
    expect(container.querySelector(".xterm")).not.toBeNull();
    expect(client.spawns).toHaveLength(1);
    expect(client.handles).toHaveLength(1);
  });

  it("updates its palette without restarting the shell session", async () => {
    const client = new FakePtyClient();
    const root = document.documentElement;
    root.style.setProperty("--ui-canvas", "#111715");
    root.style.setProperty("--ui-foreground", "#f0f4f1");
    root.style.setProperty("--ui-accent", "#82dbad");
    root.style.setProperty("--ui-selection", "#2b6045");
    try {
      let terminal!: XTerm;
      render(<Terminal client={client} onTerminal={(value) => { terminal = value; }} />);
      await settle();
      expect(terminal.options.theme?.background).toBe("#111715");
      root.style.setProperty("--ui-canvas", "#ffffff");
      await settle();
      expect(terminal.options.theme?.background).toBe("#ffffff");
      expect(client.spawns).toHaveLength(1);
    } finally {
      for (const role of ["canvas", "foreground", "accent", "selection"]) root.style.removeProperty(`--ui-${role}`);
    }
  });

  it("sends the keys the user types to the session", async () => {
    const client = new FakePtyClient();
    let term!: XTerm;
    render(<Terminal client={client} onTerminal={(t) => (term = t)} />);
    await settle();
    term.input("echo hi\r", true);
    await settle();
    expect(client.handles[0].writes.join("")).toBe("echo hi\r");
  });

  it("renders what the session prints", async () => {
    const client = new FakePtyClient();
    let term!: XTerm;
    render(<Terminal client={client} onTerminal={(t) => (term = t)} />);
    await settle();
    client.output(0, bytes("hello from the shell\r\nsecond line\r\n"));
    await waitFor(() => expect(line(term, 1)).toContain("second line"));
    expect(line(term, 0)).toContain("hello from the shell");
    await waitFor(() => expect(client.handles[0].acks.reduce((a, b) => a + b, 0)).toBe(bytes("hello from the shell\r\nsecond line\r\n").length));
  });

  it("renders text that an escape sequence and a split character make hard to read, byte for byte", async () => {
    const client = new FakePtyClient();
    let term!: XTerm;
    render(<Terminal client={client} onTerminal={(t) => (term = t)} />);
    await settle();
    // "€" is three bytes; the first two arrive in one chunk and the last in the next.
    const euro = bytes("€");
    client.output(0, new Uint8Array([...bytes("\x1b[31mred\x1b[0m price "), euro[0], euro[1]]));
    client.output(0, new Uint8Array([euro[2], ...bytes("5\r\n")]));
    await waitFor(() => expect(line(term, 0)).toBe("red price €5"));
  });

  it("answers the shell's request for the cursor position, which Windows ConPTY makes at startup and waits on", async () => {
    // Without an answer, the shell on Windows never starts. The answer is the terminal's, not ours: it is the
    // reply xterm itself types back, passing through the keystroke path to the session.
    const client = new FakePtyClient();
    render(<Terminal client={client} />);
    await settle();
    client.output(0, bytes("\x1b[6n"));
    await waitFor(() => expect(client.handles[0].writes.join("")).toMatch(/\x1b\[\d+;\d+R/));
  });

  it("shows that the process ended", async () => {
    const client = new FakePtyClient();
    let term!: XTerm;
    render(<Terminal client={client} onTerminal={(t) => (term = t)} />);
    await settle();
    client.output(0, bytes("bye\r\n"));
    client.exit(0, 0);
    // The message goes on its own line after a blank one, below everything the program printed.
    await waitFor(() => expect(line(term, 2)).toBe("[process exited with code 0]"));
    expect(line(term, 0)).toBe("bye");
  });

  it("ends the session when it goes away", async () => {
    const client = new FakePtyClient();
    const { unmount } = render(<Terminal client={client} />);
    await settle();
    unmount();
    await settle();
    expect(client.handles[0].kills).toBe(1);
  });

  it("ends the session that was still starting when it went away", async () => {
    const client = new FakePtyClient();
    const release = client.hold();
    const { unmount } = render(<Terminal client={client} />);
    unmount();
    release();
    await settle();
    expect(client.handles).toHaveLength(1);
    expect(client.handles[0].kills).toBe(1);
  });

  it("leaves exactly one live session when React mounts it twice in development", async () => {
    const client = new FakePtyClient();
    render(
      <StrictMode>
        <Terminal client={client} />
      </StrictMode>
    );
    await settle();
    await settle();
    expect(client.handles.length).toBe(client.spawns.length);
    const live = client.handles.filter((h) => h.kills === 0);
    expect(live).toHaveLength(1);
  });

  it("starts the session in the directory it was given", async () => {
    const client = new FakePtyClient();
    render(<Terminal client={client} cwd="C:/work/project" />);
    await settle();
    expect(client.spawns[0].options.cwd).toBe("C:/work/project");
  });

  it("does not fit the terminal to a host that has no size, as one inside a hidden panel has, and fits it when it has one", async () => {
    // A hidden element reports its declared size ("100%") rather than none, so fitting it would shrink the terminal,
    // and the shell behind it, to a few columns and reflow what it had printed. Seen in the real window.
    const callbacks: Array<() => void> = [];
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(callback: () => void) {
          callbacks.push(callback);
        }
        observe() {}
        unobserve() {}
        disconnect() {}
      }
    );
    let size = { width: 0, height: 0 };
    const isHost = (el: HTMLElement) => el.classList.contains("terminal-host");
    vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockImplementation(function (this: HTMLElement) {
      return isHost(this) ? size.width : 0;
    });
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return isHost(this) ? size.height : 0;
    });
    const fit = vi.spyOn(FitAddon.prototype, "fit").mockImplementation(() => {});

    render(<Terminal client={new FakePtyClient()} />);
    await settle();
    callbacks.forEach((callback) => callback());
    expect(fit).not.toHaveBeenCalled();

    size = { width: 400, height: 300 };
    callbacks.forEach((callback) => callback());
    expect(fit).toHaveBeenCalledTimes(1);

    size = { width: 0, height: 300 };
    callbacks.forEach((callback) => callback());
    size = { width: 400, height: 0 };
    callbacks.forEach((callback) => callback());
    expect(fit).toHaveBeenCalledTimes(1);
  });
});
