import type { Cdp } from "../lib/cdp.ts";
import type { Recorder } from "../lib/evidence.ts";
import type { ConsoleCollector, RawCall } from "../lib/page.ts";
import type { Evidence } from "../inventory.ts";

export interface ScenarioContext {
  /** The scenario's id; every piece of evidence it records is filed under it. */
  id: string;
  cdp: Cdp;
  rec: Recorder;
  console: ConsoleCollector;
  /** A new folder for fixtures. Removed after the run. */
  workDir: string;
  /** The app's data folder for this run's identifier (where the audit log lives). */
  appDataDir: string;
  /** The app's process id, for the memory evidence. */
  pid: number;
  /** Starts from a fresh page: no remembered folder, the shell on screen, the page instrumented. */
  freshPage(): Promise<void>;
  /**
   * Records ONE element of the page as it is now (screenshot, text, accessibility outline of `scope`, a CSS selector)
   * and the console and calls since the last capture. The window also shows live Dream Studio data that differs every
   * run, so a scenario names the panel it is testing and never records the whole window.
   */
  capture(label: string, kinds: readonly Evidence[], scope: string): Promise<void>;
  /** The Tauri commands the page has called since the last capture, without clearing them. */
  peekCalls(): Promise<RawCall[]>;
  /** Records the app data folder as a list of files and hashes. */
  captureDataDir(label: string): void;
  /** Records the app's whole process tree's memory. A measurement: it is not part of what two runs must agree on. */
  captureMemory(label: string): void;
  check(name: string, ok: boolean, detail?: string): void;
}

export interface Scenario {
  id: string;
  /** What it does, in a sentence, for the report. */
  summary: string;
  run(ctx: ScenarioContext): Promise<void>;
}

export const EVERYTHING: readonly Evidence[] = ["screenshot", "text", "a11y", "console", "calls"];
