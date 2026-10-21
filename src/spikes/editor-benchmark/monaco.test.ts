// @vitest-environment jsdom
import { runAdapterContract } from "./contract";
import { MonacoAdapter } from "./monaco-adapter";

// Monaco asks the window for display facts that jsdom does not implement. These stand-ins answer
// "no" and "nothing", so Monaco starts; they do not fake any editing behaviour the tests rely on.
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

runAdapterContract("Monaco", () => new MonacoAdapter());
