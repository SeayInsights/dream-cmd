// @vitest-environment jsdom
import { act, cleanup, render } from "@testing-library/react";
import { FitAddon } from "@xterm/addon-fit";
import type { Terminal as XTerm } from "@xterm/xterm";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { FakePtyClient } from "./fakePty";
import { Terminal } from "./Terminal";
import { DEFAULT_SCROLLBACK, MAX_SCROLLBACK, readScrollbackSetting, resolveScrollback, SCROLLBACK_KEY } from "./terminalSettings";

let observers: Array<() => void> = [];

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
});

beforeEach(() => {
  observers = [];
  // A resize observer the test can fire by hand.
  globalThis.ResizeObserver = class {
    private connected = true;
    constructor(callback: ResizeObserverCallback) {
      // Like a real observer, it says nothing once it has been disconnected.
      observers.push(() => {
        if (this.connected) callback([], this as unknown as ResizeObserver);
      });
    }
    observe() {}
    unobserve() {}
    disconnect() {
      this.connected = false;
    }
  } as unknown as typeof ResizeObserver;
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));
const written = (term: XTerm, data: string) => new Promise<void>((resolve) => term.write(data, resolve));

describe("scrollback setting", () => {
  it("is the default when nothing sensible is set", () => {
    for (const value of [undefined, null, "", "abc", NaN, Infinity, {}, [], true]) {
      expect(resolveScrollback(value), String(value)).toBe(DEFAULT_SCROLLBACK);
    }
  });

  it("is the number given, as a whole number, within the limits", () => {
    expect(resolveScrollback(500)).toBe(500);
    expect(resolveScrollback("750")).toBe(750);
    expect(resolveScrollback(99.9)).toBe(99);
    expect(resolveScrollback(0)).toBe(0);
  });

  it("can never exceed the cap that keeps the terminal inside the memory budget, whatever is asked", () => {
    expect(resolveScrollback(MAX_SCROLLBACK + 1)).toBe(MAX_SCROLLBACK);
    expect(resolveScrollback(1e12)).toBe(MAX_SCROLLBACK);
    expect(resolveScrollback("999999999")).toBe(MAX_SCROLLBACK);
    expect(resolveScrollback(-5)).toBe(0);
  });

  it("has a default and a cap that make sense together", () => {
    expect(DEFAULT_SCROLLBACK).toBeGreaterThan(0);
    expect(DEFAULT_SCROLLBACK).toBeLessThanOrEqual(MAX_SCROLLBACK);
  });

  it("is read from storage under its own key, and falls back to the default when storage is empty or fails", () => {
    const store = (value: string | null) => ({ getItem: (key: string) => (key === SCROLLBACK_KEY ? value : "wrong key") });
    expect(readScrollbackSetting(store("1234"))).toBe(1234);
    expect(readScrollbackSetting(store(null))).toBe(DEFAULT_SCROLLBACK);
    expect(readScrollbackSetting(store("not a number"))).toBe(DEFAULT_SCROLLBACK);
    expect(readScrollbackSetting(store("1e12"))).toBe(MAX_SCROLLBACK);
    expect(
      readScrollbackSetting({
        getItem: () => {
          throw new Error("storage is blocked");
        }
      })
    ).toBe(DEFAULT_SCROLLBACK);
    expect(readScrollbackSetting(undefined)).toBe(DEFAULT_SCROLLBACK);
  });
});

describe("Terminal scrollback", () => {
  it("gives xterm the scrollback that was asked for, within the cap", async () => {
    let term!: XTerm;
    render(<Terminal client={new FakePtyClient()} scrollback={300} onTerminal={(t) => (term = t)} />);
    await settle();
    expect(term.options.scrollback).toBe(300);
  });

  it("caps an excessive request before it reaches xterm", async () => {
    let term!: XTerm;
    render(<Terminal client={new FakePtyClient()} scrollback={50_000_000} onTerminal={(t) => (term = t)} />);
    await settle();
    expect(term.options.scrollback).toBe(MAX_SCROLLBACK);
  });

  it("uses the stored setting when no scrollback is passed, and the default when storage cannot be read", async () => {
    // jsdom has no storage without a real origin, so a stand-in is installed for the page.
    const original = Object.getOwnPropertyDescriptor(window, "localStorage");
    const install = (storage: unknown) => Object.defineProperty(window, "localStorage", { value: storage, configurable: true });
    try {
      install({ getItem: (key: string) => (key === SCROLLBACK_KEY ? "640" : null) });
      let term!: XTerm;
      const first = render(<Terminal client={new FakePtyClient()} onTerminal={(t) => (term = t)} />);
      await settle();
      expect(term.options.scrollback).toBe(640);
      first.unmount();

      install({
        getItem: () => {
          throw new Error("storage is blocked");
        }
      });
      render(<Terminal client={new FakePtyClient()} onTerminal={(t) => (term = t)} />);
      await settle();
      expect(term.options.scrollback).toBe(DEFAULT_SCROLLBACK);
    } finally {
      if (original) Object.defineProperty(window, "localStorage", original);
      else Reflect.deleteProperty(window, "localStorage");
    }
  });

  it("really discards lines beyond the scrollback", async () => {
    let term!: XTerm;
    render(<Terminal client={new FakePtyClient()} scrollback={100} onTerminal={(t) => (term = t)} />);
    await settle();
    let text = "";
    for (let i = 0; i < 1000; i++) text += `line ${i}\r\n`;
    await written(term, text);
    expect(term.buffer.active.length).toBeLessThanOrEqual(term.rows + 100);
    expect(term.buffer.active.getLine(term.buffer.active.length - 2)?.translateToString(true)).toBe("line 999");
    expect(term.buffer.active.getLine(0)?.translateToString(true)).not.toBe("line 0");
  });

  it("keeps every line when the scrollback is larger than the output", async () => {
    let term!: XTerm;
    render(<Terminal client={new FakePtyClient()} scrollback={5000} onTerminal={(t) => (term = t)} />);
    await settle();
    let text = "";
    for (let i = 0; i < 200; i++) text += `row ${i}\r\n`;
    await written(term, text);
    expect(term.buffer.active.getLine(0)?.translateToString(true)).toBe("row 0");
  });
});

describe("Terminal resize", () => {
  it("tells the session when the terminal's size changes", async () => {
    const client = new FakePtyClient();
    let term!: XTerm;
    render(<Terminal client={client} onTerminal={(t) => (term = t)} />);
    await settle();
    act(() => term.resize(120, 33));
    await settle();
    expect(client.handles[0].resizes).toEqual([[33, 120]]);
  });

  // jsdom lays nothing out, so every element is 0 by 0, and a terminal is not fitted to a host with no size
  // (Terminal.test.tsx). These give the terminal's host a size, as a shown one has.
  const showHost = () => {
    const isHost = (el: HTMLElement) => el.classList.contains("terminal-host");
    vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockImplementation(function (this: HTMLElement) {
      return isHost(this) ? 400 : 0;
    });
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return isHost(this) ? 300 : 0;
    });
  };

  it("fits the terminal to its container once when it appears and again whenever the container is resized", async () => {
    showHost();
    const fit = vi.spyOn(FitAddon.prototype, "fit").mockImplementation(() => {});
    render(<Terminal client={new FakePtyClient()} />);
    await settle();
    const afterMount = fit.mock.calls.length;
    expect(afterMount).toBeGreaterThanOrEqual(1);
    expect(observers).toHaveLength(1);
    act(() => observers[0]());
    act(() => observers[0]());
    expect(fit.mock.calls.length).toBe(afterMount + 2);
  });

  it("stops watching the container, and stops fitting, once it is gone", async () => {
    showHost();
    const fit = vi.spyOn(FitAddon.prototype, "fit").mockImplementation(() => {});
    const { unmount } = render(<Terminal client={new FakePtyClient()} />);
    await settle();
    expect(fit.mock.calls.length).toBeGreaterThanOrEqual(1);
    unmount();
    const before = fit.mock.calls.length;
    act(() => observers[0]?.());
    expect(fit.mock.calls.length).toBe(before);
  });
});
