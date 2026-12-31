// Stand-in data for the Map tab's tests.
import type { MapImports } from "./mapClient";

export const IMPORTS: MapImports = {
  layers: [{ name: "app", files: 2, rank: 0 }, { name: "ui", files: 3, rank: 1 }, { name: "lib", files: 5, rank: 2 }],
  links: [
    { from: "app", to: "ui", pairs: 2, examples: [{ from: "app/main.ts", line: 12, to: "ui/index.tsx" }, { from: "app/other.ts", line: 3, to: "ui/button.tsx" }] },
    { from: "app", to: "lib", pairs: 1, examples: [{ from: "app/main.ts", line: 4, to: "lib/core.ts" }] },
    { from: "lib", to: "app", pairs: 1, examples: [{ from: "lib/hooks.ts", line: 9, to: "app/state.ts" }] }
  ],
  files: [
    { path: "lib/core.ts", layer: "lib", imports: 0, importedBy: 4 },
    { path: "lib/hooks.ts", layer: "lib", imports: 1, importedBy: 1 },
    { path: "app/main.ts", layer: "app", imports: 3, importedBy: 0 }
  ],
  parsed: 10,
  skipped: 0,
  truncated: false,
  notices: []
};
