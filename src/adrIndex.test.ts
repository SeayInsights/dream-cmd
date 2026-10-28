import { describe, expect, it } from "vitest";

// docs/adr/README.md sets the rules for decision records. These tests keep the files and the
// index from drifting apart: a decision with no index row, a row with no file, a repeated or
// skipped number, or a status outside the allowed three.
const files = import.meta.glob("../docs/adr/*.md", {
  query: "?raw",
  import: "default",
  eager: true
}) as Record<string, string>;

const readme = files["../docs/adr/README.md"] ?? "";

const adrs = Object.entries(files)
  .map(([path, text]) => ({ name: path.split("/").pop() ?? "", text }))
  .filter(({ name }) => name !== "README.md")
  .map(({ name, text }) => ({ name, text, number: Number(name.slice(0, 4)) }))
  .sort((a, b) => a.number - b.number);

function statusOf(text: string): string | null {
  const match = text.match(/^Status:\s*(proposed|accepted|superseded by \d{4})/im);
  return match ? match[1].toLowerCase() : null;
}

const indexRows = [...readme.matchAll(/^\|\s*\[(\d{4})\]\(([^)]+)\)\s*\|[^|]*\|\s*([^|]+?)\s*\|\s*$/gm)].map(
  (row) => ({ number: Number(row[1]), link: row[2], status: row[3].toLowerCase() })
);

describe("ADR files and index", () => {
  it("finds the README and at least one decision", () => {
    expect(readme).toContain("# Architecture Decision Records");
    expect(adrs.length).toBeGreaterThan(0);
  });

  it("names every decision NNNN-short-name.md", () => {
    const bad = adrs.filter(({ name }) => !/^\d{4}-[a-z0-9]+(-[a-z0-9]+)*\.md$/.test(name)).map(({ name }) => name);
    expect(bad).toEqual([]);
  });

  it("numbers decisions from 0001 with no gap and no repeat", () => {
    expect(adrs.map(({ number }) => number)).toEqual(adrs.map((_, i) => i + 1));
  });

  it("gives every decision a status of proposed, accepted, or superseded by NNNN", () => {
    const bad = adrs.filter(({ text }) => statusOf(text) === null).map(({ name }) => name);
    expect(bad).toEqual([]);
  });

  it("names a decision that exists when one is superseded", () => {
    const numbers = new Set(adrs.map(({ number }) => number));
    const dangling = adrs
      .map(({ name, text }) => ({ name, by: statusOf(text)?.match(/^superseded by (\d{4})$/)?.[1] }))
      .filter(({ by }) => by !== undefined && !numbers.has(Number(by)))
      .map(({ name }) => name);
    expect(dangling).toEqual([]);
  });

  it("lists every decision in the index with its file name and its own status, and nothing else", () => {
    expect(indexRows.map(({ number }) => number)).toEqual(adrs.map(({ number }) => number));
    for (const adr of adrs) {
      const row = indexRows.find(({ number }) => number === adr.number);
      expect(row?.link, adr.name).toBe(adr.name);
      expect(row?.status, adr.name).toBe(statusOf(adr.text));
    }
  });
});
