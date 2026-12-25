import { emptyLibrary, normalizeLibrary, type FolderLibrary, type SkillRecord } from "./skills";
import { tauriSkillsClient, type SkillLink } from "./tauriSkills";

export interface SkillStore {
  read(folder: string): Promise<FolderLibrary>;
  write(folder: string, library: FolderLibrary): Promise<FolderLibrary>;
}

const PREFIX = "dream-command.library.v1:";

function readLocal(folder: string): FolderLibrary {
  try {
    const raw = localStorage.getItem(PREFIX + folder);
    return raw ? normalizeLibrary(JSON.parse(raw)) : emptyLibrary();
  } catch {
    return emptyLibrary();
  }
}

function linksOf(equipped: Record<string, string[]>): SkillLink[] {
  const links: SkillLink[] = [];
  for (const [agent_id, ids] of Object.entries(equipped)) {
    for (const skill_id of ids) links.push({ agent_id, skill_id });
  }
  return links;
}

function equippedOf(links: SkillLink[], skills: SkillRecord[]): Record<string, string[]> {
  const known = new Set(skills.map((skill) => skill.id));
  const equipped: Record<string, string[]> = {};
  for (const link of links) {
    if (!known.has(link.skill_id)) continue;
    (equipped[link.agent_id] ??= []).push(link.skill_id);
  }
  return equipped;
}

function rememberTemplates(folder: string, templates: FolderLibrary["templates"], packages: FolderLibrary["packages"]) {
  localStorage.setItem(PREFIX + folder, JSON.stringify({ skills: [], templates, packages, equipped: {} }));
}

const usesDatabase = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const browserSkillStore: SkillStore = {
  async read(folder) {
    const local = readLocal(folder);
    if (!usesDatabase()) return local;
    let stored = await tauriSkillsClient.list(folder);
    if (stored.skills.length === 0 && local.skills.length > 0) {
      stored = await tauriSkillsClient.save(folder, local.skills, linksOf(local.equipped));
    }
    rememberTemplates(folder, local.templates, local.packages);
    return normalizeLibrary({ skills: stored.skills, templates: local.templates, packages: local.packages, equipped: equippedOf(stored.equipped, stored.skills) });
  },
  async write(folder, library) {
    if (!usesDatabase()) {
      localStorage.setItem(PREFIX + folder, JSON.stringify(library));
      return library;
    }
    rememberTemplates(folder, library.templates, library.packages ?? []);
    const stored = await tauriSkillsClient.save(folder, library.skills, linksOf(library.equipped));
    return normalizeLibrary({ skills: stored.skills, templates: library.templates, packages: library.packages, equipped: equippedOf(stored.equipped, stored.skills) });
  }
};

/** A store that stays in memory. Tests use it so they do not touch the browser store. */
export class MemorySkillStore implements SkillStore {
  library = emptyLibrary();
  read() {
    return Promise.resolve(this.library);
  }
  write(_folder: string, library: FolderLibrary) {
    this.library = library;
    return Promise.resolve(this.library);
  }
}
