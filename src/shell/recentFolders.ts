const KEY = "dream-command.recent-folders";
const LIMIT = 8;

/** The folders opened lately, newest first. Empty when nothing is stored or storage is unavailable. */
export function readRecentFolders(): string[] {
  try {
    const parsed: unknown = JSON.parse(window.localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === "string" && item.trim() !== "").slice(0, LIMIT) : [];
  } catch {
    return [];
  }
}

/** Puts a folder at the front of the list, once, and keeps the list short. Returns the new list. */
export function rememberFolder(path: string): string[] {
  const next = [path, ...readRecentFolders().filter((item) => item !== path)].slice(0, LIMIT);
  try {
    window.localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // the list lasts for this window when storage is unavailable
  }
  return next;
}
