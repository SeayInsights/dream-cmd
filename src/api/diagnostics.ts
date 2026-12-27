import { invoke } from "@tauri-apps/api/core";

export interface DiagnosticsPlace {
  name: string;
  path: string;
  bytes: number;
  exists: boolean;
}

export interface DiagnosticsReport {
  app_version: string;
  os: string;
  arch: string;
  places: DiagnosticsPlace[];
}

export interface DiagnosticsClient {
  report(): Promise<DiagnosticsReport>;
  /** Asks where to save and writes the report and the end of the log there. Resolves the path, or null if the owner closed the dialog. */
  exportBundle(): Promise<string | null>;
}

export const tauriDiagnosticsClient: DiagnosticsClient = {
  report: () => invoke<DiagnosticsReport>("diagnostics_report"),
  exportBundle: () => invoke<string | null>("diagnostics_export")
};

const UNITS = ["B", "KB", "MB", "GB"];
export function formatBytes(bytes: number): string {
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) { value /= 1024; unit += 1; }
  return `${unit === 0 ? value : value.toFixed(1)} ${UNITS[unit]}`;
}
