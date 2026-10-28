// How many lines of history a terminal keeps. Every line costs memory in the webview (ADR 0002), so the
// number is a setting with a ceiling, and nothing a user, a stored value or a caller passes can raise it
// past the ceiling.

export const SCROLLBACK_KEY = "dreamCommand.terminal.scrollback";
export const DEFAULT_SCROLLBACK = 2000;
export const MAX_SCROLLBACK = 20000;

/** A whole number of lines between 0 and the ceiling; the default for anything that is not a number. */
export function resolveScrollback(value: unknown): number {
  const number = typeof value === "number" ? value : typeof value === "string" && value.trim() !== "" ? Number(value) : NaN;
  if (!Number.isFinite(number)) return DEFAULT_SCROLLBACK;
  return Math.min(MAX_SCROLLBACK, Math.max(0, Math.floor(number)));
}

/** The stored setting, or the default when there is none or storage cannot be read. */
export function readScrollbackSetting(storage?: Pick<Storage, "getItem">): number {
  try {
    return resolveScrollback(storage?.getItem(SCROLLBACK_KEY) ?? null);
  } catch {
    return DEFAULT_SCROLLBACK;
  }
}
