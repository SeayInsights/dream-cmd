import type { ImportLayer, ImportLink } from "./mapClient";

export const BOX_W = 132;
export const BOX_H = 44;
const GAP_X = 20;
const GAP_Y = 56;
const MARGIN = 12;
/** Boxes in one drawn row; a rank with more is drawn as several rows, in order. */
export const PER_ROW = 3;

export interface Box {
  name: string;
  files: number;
  x: number;
  y: number;
  /** The drawn row, from 0 at the top. */
  row: number;
}

export interface Layout {
  boxes: Box[];
  width: number;
  height: number;
}

/** Boxes in rows: layers of one rank share a row (or several, `PER_ROW` to a row), ranks run down the page. */
export function layoutLayers(layers: ImportLayer[]): Layout {
  const ranks = [...new Set(layers.map((layer) => layer.rank))].sort((a, b) => a - b);
  const boxes: Box[] = [];
  let row = 0;
  for (const rank of ranks) {
    const inRank = layers.filter((layer) => layer.rank === rank).sort((a, b) => b.files - a.files || a.name.localeCompare(b.name));
    for (let start = 0; start < inRank.length; start += PER_ROW) {
      inRank.slice(start, start + PER_ROW).forEach((layer, column) => {
        boxes.push({ name: layer.name, files: layer.files, x: MARGIN + column * (BOX_W + GAP_X), y: MARGIN + row * (BOX_H + GAP_Y), row });
      });
      row += 1;
    }
  }
  const columns = Math.min(PER_ROW, Math.max(1, ...ranks.map((rank) => layers.filter((layer) => layer.rank === rank).length)));
  return { boxes, width: MARGIN * 2 + columns * BOX_W + (columns - 1) * GAP_X, height: MARGIN * 2 + Math.max(1, row) * BOX_H + Math.max(0, row - 1) * GAP_Y };
}

export interface Arrow {
  link: ImportLink;
  path: string;
  /** Drawn from the bottom of the importing box to the top of the imported one; false when it runs back up or sideways. */
  down: boolean;
}

/** One curve per link. Several leaving or entering the same box are spread along its edge so they do not lie on one another. */
export function arrowsFor(links: ImportLink[], layout: Layout): Arrow[] {
  const at = new Map(layout.boxes.map((box) => [box.name, box]));
  const usable = links.filter((link) => at.has(link.from) && at.has(link.to));
  const spread = (key: (link: ImportLink) => string, other: (link: ImportLink) => Box) => {
    const groups = new Map<string, ImportLink[]>();
    for (const link of usable) groups.set(key(link), [...(groups.get(key(link)) ?? []), link]);
    const offsets = new Map<ImportLink, number>();
    for (const group of groups.values()) {
      group.sort((a, b) => other(a).x - other(b).x || other(a).y - other(b).y);
      group.forEach((link, index) => offsets.set(link, ((index + 1) / (group.length + 1) - 0.5) * BOX_W * 0.8));
    }
    return offsets;
  };
  const leaving = spread((link) => link.from, (link) => at.get(link.to)!);
  const entering = spread((link) => link.to, (link) => at.get(link.from)!);
  return usable.map((link) => {
    const a = at.get(link.from)!;
    const b = at.get(link.to)!;
    const down = b.row > a.row;
    const x1 = a.x + BOX_W / 2 + (leaving.get(link) ?? 0);
    const x2 = b.x + BOX_W / 2 + (entering.get(link) ?? 0);
    const y1 = down ? a.y + BOX_H : a.y;
    const y2 = down ? b.y : b.y + BOX_H;
    const bend = down ? 34 : -34;
    return { link, down, path: `M ${x1} ${y1} C ${x1} ${y1 + bend}, ${x2} ${y2 - bend}, ${x2} ${y2}` };
  });
}

/** A layer's name for a box: the tail of a long path, whole in its tooltip. */
export function boxLabel(name: string): string {
  if (name === "") return "top level";
  return name.length <= 18 ? name : `…${name.slice(-17)}`;
}
