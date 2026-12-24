import { emptyLibrary, normalizeLibrary, type FolderLibrary } from "./skills";

export interface SkillStore {
  read(folder: string): FolderLibrary;
  write(folder: string, library: FolderLibrary): void;
}

const PREFIX = "dream-command.library.v1:";

export const browserSkillStore: SkillStore = {
  read(folder) {
    try {
      const raw = localStorage.getItem(PREFIX + folder);
      return raw ? normalizeLibrary(JSON.parse(raw)) : emptyLibrary();
    } catch {
      return emptyLibrary();
    }
  },
  write(folder, library) {
    localStorage.setItem(PREFIX + folder, JSON.stringify(library));
  }
};

/** A store that stays in memory. Tests use it so they do not touch the browser store. */
export class MemorySkillStore implements SkillStore {
  library = emptyLibrary();
  read() {
    return this.library;
  }
  write(_folder: string, library: FolderLibrary) {
    this.library = library;
  }
}
