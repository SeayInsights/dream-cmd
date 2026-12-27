import type { WorkflowRun, WorkflowStep } from "./workflowEngine";

// Saved workflows and the history of runs, kept on this computer in the window's own storage. Nothing here leaves the machine. A run's
// text is cut so that a long answer cannot fill the storage.

const SAVED_KEY = "dream-command.workflows.saved";
const HISTORY_KEY = "dream-command.workflows.history";
export const MAX_SAVED = 30;
export const MAX_HISTORY = 20;
const MAX_OUTPUT = 20_000;

export interface SavedWorkflow {
  name: string;
  steps: WorkflowStep[];
}

export interface RunRecord {
  id: string;
  /** Milliseconds since the epoch when it ended. */
  at: number;
  folder: string;
  steps: WorkflowStep[];
  run: WorkflowRun;
}

function read<T>(storage: Storage, key: string): T[] {
  try {
    const parsed: unknown = JSON.parse(storage.getItem(key) ?? "[]");
    return Array.isArray(parsed) ? (parsed as T[]) : [];
  } catch {
    return [];
  }
}

/** Writes what fits; storage that is full or off keeps nothing, and the caller is told. */
function write(storage: Storage, key: string, value: unknown): boolean {
  try {
    storage.setItem(key, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

const valid = (w: SavedWorkflow) => typeof w?.name === "string" && Array.isArray(w.steps) && w.steps.every((s) => typeof s?.id === "string" && typeof s.promptTemplate === "string");

export function readSaved(storage: Storage = window.localStorage): SavedWorkflow[] {
  return read<SavedWorkflow>(storage, SAVED_KEY).filter(valid);
}

/** Saves a workflow under its name, replacing one of the same name. */
export function saveWorkflow(workflow: SavedWorkflow, storage: Storage = window.localStorage): boolean {
  const others = readSaved(storage).filter((w) => w.name !== workflow.name);
  return write(storage, SAVED_KEY, [workflow, ...others].slice(0, MAX_SAVED));
}

export function deleteWorkflow(name: string, storage: Storage = window.localStorage): boolean {
  return write(storage, SAVED_KEY, readSaved(storage).filter((w) => w.name !== name));
}

export function readHistory(storage: Storage = window.localStorage): RunRecord[] {
  return read<RunRecord>(storage, HISTORY_KEY).filter((r) => typeof r?.id === "string" && Array.isArray(r.steps) && Array.isArray(r.run?.steps));
}

/** Adds a finished run, newest first; the oldest go when there are more than `MAX_HISTORY`. */
export function recordRun(record: RunRecord, storage: Storage = window.localStorage): boolean {
  const cut: RunRecord = { ...record, run: { ...record.run, steps: record.run.steps.map((s) => ({ ...s, output: s.output.slice(0, MAX_OUTPUT) })) } };
  return write(storage, HISTORY_KEY, [cut, ...readHistory(storage).filter((r) => r.id !== record.id)].slice(0, MAX_HISTORY));
}

export function clearHistory(storage: Storage = window.localStorage): boolean {
  return write(storage, HISTORY_KEY, []);
}
