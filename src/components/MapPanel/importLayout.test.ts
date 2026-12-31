import { describe, expect, it } from "vitest";
import { arrowsFor, BOX_H, BOX_W, boxLabel, layoutLayers, PER_ROW } from "./importLayout";

describe("the import diagram's layout", () => {
  const layers = [
    { name: "app", files: 2, rank: 0 },
    { name: "a", files: 9, rank: 1 }, { name: "b", files: 8, rank: 1 }, { name: "c", files: 7, rank: 1 }, { name: "d", files: 6, rank: 1 },
    { name: "lib", files: 5, rank: 2 }
  ];

  it("puts ranks down the page, wraps a wide rank into more rows, and never lets two boxes overlap", () => {
    const { boxes } = layoutLayers(layers);
    const row = (name: string) => boxes.find((b) => b.name === name)!.row;
    expect([row("app"), row("a"), row("d"), row("lib")]).toEqual([0, 1, 2, 3]);
    expect(boxes.filter((b) => b.row === 1)).toHaveLength(PER_ROW);
    for (const a of boxes) for (const b of boxes) {
      if (a !== b) expect(a.x + BOX_W <= b.x || b.x + BOX_W <= a.x || a.y + BOX_H <= b.y || b.y + BOX_H <= a.y, `${a.name} overlaps ${b.name}`).toBe(true);
    }
  });

  it("draws a downward arrow from one box's bottom to another's top, and marks one that runs back up", () => {
    const layout = layoutLayers(layers);
    const link = (from: string, to: string) => ({ from, to, pairs: 1, examples: [] });
    const [down, up, gone] = arrowsFor([link("app", "a"), link("lib", "app"), link("app", "missing")], layout);
    expect(down.down).toBe(true);
    expect(up.down).toBe(false);
    expect(gone).toBeUndefined();
    expect(down.path.startsWith("M ")).toBe(true);
  });

  it("shortens a long folder name from the left and names the top level", () => {
    expect(boxLabel("src/components/Editor")).toBe("…components/Editor");
    expect(boxLabel("")).toBe("top level");
  });
});
