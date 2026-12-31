import { useMemo, useState } from "react";
import { arrowsFor, BOX_H, BOX_W, boxLabel, layoutLayers, type Arrow } from "./importLayout";
import type { ImportExample, MapImports } from "./mapClient";

/** What the diagram has picked out: a layer (a box) or a link between two (an arrow). */
type Pick = { kind: "layer"; name: string } | { kind: "link"; from: string; to: string };

const files = (count: number) => `${count.toLocaleString()} ${count === 1 ? "file" : "files"}`;

const SHOWN_FILES = 12;
const place = (example: ImportExample) => `${example.from}:${example.line} → ${example.to}`;
const nameOf = (layer: string) => (layer === "" ? "top level" : layer);

/**
 * The imports of the folder's source files as boxes in rows (a box is a folder; the ones nothing imports are at the top) and
 * arrows (one per pair of folders where one imports the other). Hover or focus an arrow to see the file and line of some of the
 * imports behind it; click it, or a box, to keep what it shows and open a file from it. Drawn here from what Rust read; no
 * model is asked.
 */
export function ImportDiagram({ data, onOpenFile }: { data: MapImports; onOpenFile?: (path: string) => void }) {
  const layout = useMemo(() => layoutLayers(data.layers), [data.layers]);
  const arrows = useMemo(() => arrowsFor(data.links, layout), [data.links, layout]);
  const [hover, setHover] = useState<Pick | null>(null);
  const [pinned, setPinned] = useState<Pick | null>(null);
  const shown = hover ?? pinned;

  if (data.layers.length === 0) return <p className="map-quiet">No TypeScript, JavaScript, Rust or Python files were found.</p>;

  const isShown = (arrow: Arrow) => shown?.kind === "link" && shown.from === arrow.link.from && shown.to === arrow.link.to;
  // with a folder picked out, the arrows that touch it stand out and the rest fade
  const focus = shown?.kind === "layer" ? shown.name : null;
  const touches = (arrow: Arrow) => focus !== null && (arrow.link.from === focus || arrow.link.to === focus);
  const pickLink = (arrow: Arrow): Pick => ({ kind: "link", from: arrow.link.from, to: arrow.link.to });
  const link = shown?.kind === "link" ? data.links.find((l) => l.from === shown.from && l.to === shown.to) : undefined;
  const layerFiles = shown?.kind === "layer" ? data.files.filter((file) => file.layer === shown.name) : [];

  return (
    <div className="map-imports">
      {data.notices.map((notice) => <p key={notice} className="map-quiet" role="note">{notice}</p>)}
      <p className="map-quiet">{data.parsed.toLocaleString()} source files read, {data.links.length.toLocaleString()} links between {data.layers.length.toLocaleString()} folders. An arrow points from the folder that imports to the one it imports; dashed ones point back up.</p>
      <div className="map-detail" aria-live="polite">
        {!shown ? <p className="map-quiet">Hover an arrow to see the file and line behind it, or click a box to list its files.</p> : null}
        {link ? (
          <>
            <h4>{nameOf(link.from)} → {nameOf(link.to)} <span className="map-note">{link.pairs.toLocaleString()} file pairs{link.pairs > link.examples.length ? `, ${link.examples.length} shown` : ""}</span></h4>
            <ul className="map-list" aria-label="Imports behind this arrow">
              {link.examples.map((example) => (
                <li key={`${example.from}:${example.line}`}>
                  <button type="button" className="map-file" onClick={() => onOpenFile?.(example.from)}>{place(example)}</button>
                </li>
              ))}
            </ul>
          </>
        ) : null}
        {shown?.kind === "layer" ? (
          <>
            <h4>{nameOf(shown.name)} <span className="map-note">{layerFiles.length.toLocaleString()} source files{layerFiles.length > SHOWN_FILES ? `, the ${SHOWN_FILES} most connected` : ""}</span></h4>
            <ul className="map-list" aria-label="Files in this folder">
              {layerFiles.slice(0, SHOWN_FILES).map((file) => (
                <li key={file.path}>
                  <button type="button" className="map-file" onClick={() => onOpenFile?.(file.path)}>{file.path}</button>
                  <span className="map-count">{file.imports} out · {file.importedBy} in</span>
                </li>
              ))}
            </ul>
          </>
        ) : null}
      </div>
      <div className="map-diagram">
        <svg className={focus !== null ? "map-focused" : undefined} width={layout.width} height={layout.height} viewBox={`0 0 ${layout.width} ${layout.height}`} role="group" aria-label="Imports between folders">
          <defs>
            <marker id="map-head" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M 0 0 L 8 4 L 0 8 z" className="map-head" /></marker>
          </defs>
          {arrows.map((arrow) => (
            <g
              key={`${arrow.link.from}>${arrow.link.to}`}
              className={`map-arrow${arrow.down ? "" : " map-back"}${isShown(arrow) ? " map-on" : ""}${touches(arrow) ? " map-near" : ""}`}
              role="button"
              tabIndex={0}
              aria-label={`${nameOf(arrow.link.from)} imports ${nameOf(arrow.link.to)}: ${arrow.link.pairs} file pairs. ${arrow.link.examples.slice(0, 3).map(place).join("; ")}`}
              onMouseEnter={() => setHover(pickLink(arrow))}
              onMouseLeave={() => setHover(null)}
              onFocus={() => setHover(pickLink(arrow))}
              onBlur={() => setHover(null)}
              onClick={() => setPinned(pickLink(arrow))}
              onKeyDown={(event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); setPinned(pickLink(arrow)); } }}
            >
              <title>{arrow.link.examples.slice(0, 4).map(place).join("\n")}</title>
              <path d={arrow.path} className="map-hit" />
              <path d={arrow.path} className="map-line" style={{ strokeWidth: Math.min(4, 1 + Math.log2(arrow.link.pairs)) }} markerEnd="url(#map-head)" />
            </g>
          ))}
          {layout.boxes.map((box) => {
            const on = shown?.kind === "layer" && shown.name === box.name;
            return (
              <g
                key={box.name}
                className={`map-box${on ? " map-on" : ""}`}
                role="button"
                tabIndex={0}
                aria-label={`${nameOf(box.name)}, ${files(box.files)}`}
                onMouseEnter={() => setHover({ kind: "layer", name: box.name })}
                onMouseLeave={() => setHover(null)}
                onFocus={() => setHover({ kind: "layer", name: box.name })}
                onBlur={() => setHover(null)}
                onClick={() => setPinned({ kind: "layer", name: box.name })}
                onKeyDown={(event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); setPinned({ kind: "layer", name: box.name }); } }}
              >
                <title>{nameOf(box.name)}</title>
                <rect x={box.x} y={box.y} width={BOX_W} height={BOX_H} rx={6} />
                <text x={box.x + BOX_W / 2} y={box.y + 19} textAnchor="middle" className="map-box-name">{boxLabel(box.name)}</text>
                <text x={box.x + BOX_W / 2} y={box.y + 35} textAnchor="middle" className="map-box-count">{files(box.files)}</text>
              </g>
            );
          })}
        </svg>
      </div>

    </div>
  );
}
