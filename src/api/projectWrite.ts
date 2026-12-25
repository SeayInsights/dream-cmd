import { invoke } from "@tauri-apps/api/core";

export interface AddedProject {
  id: string;
  name: string;
  path: string;
}

/** Create the project folder and register it with Dream Studio. */
export function projectAdd(name: string, parent: string): Promise<AddedProject> {
  return invoke<AddedProject>("project_add", { name, parent }).catch((error) => {
    throw error instanceof Error ? error : new Error(String(error));
  });
}
