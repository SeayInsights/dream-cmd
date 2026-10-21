import type { BenchFile, EditorAdapter } from "./adapter";

export interface BenchOutcome {
  done: true;
  editor: string;
  scenario: string;
  error: string | null;
  files: { name: string; bytes: number }[];
  /** Milliseconds from asking for each file to showing it, two animation frames later. */
  openMs: number[];
  /** Milliseconds from the start of page load until the last file was shown. */
  readyMs: number;
  jsHeapBytes: number | null;
}

export interface VerifyRow {
  name: string;
  expectedChars: number;
  actualChars: number;
  equal: boolean;
}

declare global {
  interface Window {
    __bench?: BenchOutcome;
    /** Shows each opened file and compares what the editor holds with the file's text. */
    __verify?: () => VerifyRow[];
  }
}

// Line endings are compared as LF: CodeMirror stores a CRLF file with LF and re-adds the ending on save.
const normalize = (text: string) => text.replace(/\r\n?/g, "\n");

const nextFrame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));

// Drives one scenario through the adapter only, so both editors do identical work. It fetches the
// scenario's files from the local benchmark server, opens each in a tab, and publishes the outcome
// on window.__bench for the harness to read.
export async function runScenario(adapter: EditorAdapter, host: HTMLElement): Promise<void> {
  const scenario = new URLSearchParams(location.search).get("scenario") ?? "idle";
  const outcome: BenchOutcome = {
    done: true,
    editor: adapter.name,
    scenario,
    error: null,
    files: [],
    openMs: [],
    readyMs: 0,
    jsHeapBytes: null
  };
  try {
    const response = await fetch(`/scenario/${encodeURIComponent(scenario)}`);
    if (!response.ok) throw new Error(`scenario request failed: ${response.status}`);
    const files = (await response.json()) as BenchFile[];
    window.__verify = () =>
      files.map((file) => {
        adapter.activate(file.name);
        const expected = normalize(file.text);
        const actual = normalize(adapter.text());
        return { name: file.name, expectedChars: expected.length, actualChars: actual.length, equal: expected === actual };
      });
    adapter.mount(host);
    for (const file of files) {
      const started = performance.now();
      adapter.open(file);
      await nextFrame();
      await nextFrame();
      outcome.openMs.push(performance.now() - started);
      outcome.files.push({ name: file.name, bytes: new Blob([file.text]).size });
    }
    if (files.length > 1) {
      adapter.activate(files[0].name);
      await nextFrame();
    }
    outcome.readyMs = performance.now();
  } catch (error) {
    outcome.error = error instanceof Error ? error.message : String(error);
  }
  const memory = (performance as unknown as { memory?: { usedJSHeapSize: number } }).memory;
  outcome.jsHeapBytes = memory ? memory.usedJSHeapSize : null;
  window.__bench = outcome;
}
