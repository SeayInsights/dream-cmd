import { useMemo, useRef, useState } from "react";
import { modeLabel, modeOrder } from "../WorkspaceModes";
import { useModal } from "../../shell/useModal";
import { Button } from "../../ui";
import "./CommandPalette.css";

export interface PaletteAction {
  id: string;
  label: string;
  /** Where it lives: "Go to", "Open", "Window". Shown beside the label and searched with it. */
  group: string;
  /** The key that does the same thing, if there is one. */
  keys?: string;
  run: () => void;
}

/** Every key the window answers to. The palette's "Keyboard shortcuts" page lists these, so a new shortcut belongs here too. */
export const SHORTCUTS: Array<{ keys: string; does: string }> = [
  { keys: "Ctrl+K", does: "Open this command palette" },
  { keys: "Ctrl+Alt+1 … 6", does: `Switch workspace: ${modeOrder.map((id) => modeLabel[id]).join(", ")}` },
  { keys: "Ctrl+P", does: "Go to a file by name (in the editor)" },
  { keys: "Ctrl+Shift+F", does: "Search the text of the files (in the editor)" },
  { keys: "Ctrl+S", does: "Save the open file" },
  { keys: "Ctrl+= / Ctrl+-", does: "Make the window's text larger or smaller" },
  { keys: "Ctrl+0", does: "Put the text size back" },
  { keys: "Esc", does: "Close a dialog or this palette" }
];

/** Type to narrow, arrows to move, Enter to run, Esc to close. The words typed must all appear in the label or group. */
export function filterActions(actions: PaletteAction[], query: string): PaletteAction[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return actions;
  return actions.filter((action) => {
    const text = `${action.group} ${action.label}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
}

export function CommandPalette({ actions, onClose }: { actions: PaletteAction[]; onClose: () => void }) {
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState(0);
  const [page, setPage] = useState<"commands" | "shortcuts">("commands");
  const box = useRef<HTMLDivElement>(null);
  useModal(box, onClose);
  const shown = useMemo(() => filterActions(actions, query), [actions, query]);
  const at = Math.min(selected, Math.max(0, shown.length - 1));

  const run = (action: PaletteAction | undefined) => {
    if (!action) return;
    onClose();
    action.run();
  };

  if (page === "shortcuts") {
    return (
      <div className="cp-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}>
        <div ref={box} tabIndex={-1} role="dialog" aria-modal="true" aria-label="Keyboard shortcuts" className="cp-dialog">
          <h2 className="cp-title">Keyboard shortcuts</h2>
          <dl className="cp-keys">
            {SHORTCUTS.map((item) => (
              <div key={item.keys}><dt><kbd>{item.keys}</kbd></dt><dd>{item.does}</dd></div>
            ))}
          </dl>
          <button type="button" onClick={() => setPage("commands")}>Back to commands</button>
        </div>
      </div>
    );
  }

  return (
    <div className="cp-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}>
      <div ref={box} tabIndex={-1} role="dialog" aria-modal="true" aria-label="Command palette" className="cp-dialog">
        <input
          className="cp-input"
          aria-label="Type a command"
          placeholder="Type a command, for example: board, theme, audit"
          value={query}
          spellCheck={false}
          onChange={(event) => { setQuery(event.target.value); setSelected(0); }}
          onKeyDown={(event) => {
            if (event.key === "ArrowDown") { event.preventDefault(); setSelected(Math.min(shown.length - 1, at + 1)); }
            else if (event.key === "ArrowUp") { event.preventDefault(); setSelected(Math.max(0, at - 1)); }
            else if (event.key === "Enter") { event.preventDefault(); run(shown[at]); }
          }}
        />
        <ul aria-label="Commands" className="cp-list">
          {shown.map((action, index) => (
            <li key={action.id}>
              <button type="button" className={index === at ? "cp-row cp-selected" : "cp-row"} aria-current={index === at} onMouseEnter={() => setSelected(index)} onClick={() => run(action)}>
                <span className="cp-group">{action.group}</span>
                <span className="cp-label">{action.label}</span>
                {action.keys ? <kbd>{action.keys}</kbd> : null}
              </button>
            </li>
          ))}
        </ul>
        {shown.length === 0 ? <p className="cp-note">No command matches that.</p> : null}
        <Button className="cp-link" onClick={() => setPage("shortcuts")}>Keyboard shortcuts</Button>
      </div>
    </div>
  );
}
