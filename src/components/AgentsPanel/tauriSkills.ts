import { invoke } from "@tauri-apps/api/core";
import { SessionCallError } from "../SessionsPanel/sessions";
import type { SkillRecord } from "./skills";

export interface SkillLink {
  agent_id: string;
  skill_id: string;
}

export interface StoredSkills {
  skills: SkillRecord[];
  equipped: SkillLink[];
}

async function rethrow<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    if (typeof error === "object" && error !== null && "code" in error && "message" in error) {
      const { code, message } = error as { code: unknown; message: unknown };
      throw new SessionCallError(String(code), String(message));
    }
    throw new SessionCallError("unexpected", error instanceof Error ? error.message : String(error));
  }
}

/** Skills live in agents.db. The window sends the rows and reads back what the file stored. */
export function createTauriSkillsClient() {
  return {
    list: (project: string) => rethrow(invoke("skill_list", { project }) as Promise<StoredSkills>),
    save: (project: string, skills: SkillRecord[], equipped: SkillLink[]) => rethrow(invoke("skill_save", { project, skills, equipped }) as Promise<StoredSkills>)
  };
}

export const tauriSkillsClient = createTauriSkillsClient();
