// The instant (milliseconds since the epoch) a Dream Studio timestamp names. The database holds two
// text forms: "YYYY-MM-DD HH:MM:SS" (UTC, no offset) and ISO-8601 with an offset or Z. They do not
// sort together as text, so anything ordered by time must compare instants. Empty or unparseable
// values sort before every real instant.
export function instantOf(timestamp: string): number {
  const text = timestamp.trim();
  if (!text) return Number.NEGATIVE_INFINITY;
  const iso = text.replace(" ", "T");
  const hasOffset = /(?:[zZ]|[+-]\d{2}:?\d{2})$/.test(iso);
  const parsed = Date.parse(hasOffset ? iso : `${iso}Z`);
  return Number.isNaN(parsed) ? Number.NEGATIVE_INFINITY : parsed;
}

// Sort comparator: newest first, by instant. Two unknown times compare equal rather than NaN.
export function newestFirst(a: string, b: string): number {
  const x = instantOf(a);
  const y = instantOf(b);
  return x === y ? 0 : y > x ? 1 : -1;
}
