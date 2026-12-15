// The scenarios the runner has. The inventory may only name an id from this list, and behavior/run.test.ts checks that
// every id here has an implementation whose own id matches.
import { audit } from "./audit.ts";
import { changes } from "./changes.ts";
import { files } from "./files.ts";
import type { Scenario } from "./types.ts";

export const scenarioIds = ["files", "changes", "audit"] as const;
export type ScenarioId = (typeof scenarioIds)[number];

export const scenarios: Record<ScenarioId, Scenario> = { files, changes, audit };
