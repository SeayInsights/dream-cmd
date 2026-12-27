/** One line for a record whose shape this window does not own (a check, an event, an item of evidence): its name, its result and what it said. */
export function describeItem(item: unknown): string {
  if (item === null || item === undefined) return "";
  if (typeof item === "string" || typeof item === "number" || typeof item === "boolean") return String(item);
  if (typeof item !== "object") return String(item);
  const record = item as Record<string, unknown>;
  const pick = (...keys: string[]) => {
    for (const key of keys) {
      const value = record[key];
      if (typeof value === "string" && value.trim() !== "") return value.trim();
      if (typeof value === "number" || typeof value === "boolean") return String(value);
    }
    return "";
  };
  const name = pick("id", "name", "check", "gate", "type", "kind", "event");
  const result = pick("status", "result", "verdict", "outcome", "exit_code");
  const said = pick("message", "summary", "detail", "reason", "command");
  const line = [name, result !== "" ? `(${result})` : "", said !== "" ? `: ${said}` : ""].join("").trim();
  if (line !== "" && line !== ":") return line.length > 240 ? `${line.slice(0, 237)}…` : line;
  const raw = JSON.stringify(item);
  return raw.length > 160 ? `${raw.slice(0, 157)}…` : raw;
}
