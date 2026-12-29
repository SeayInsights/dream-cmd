import { useRef, useState } from "react";
import { Plus, X } from "lucide-react";
import { Terminal, type TerminalProps } from "./Terminal";

interface TerminalTab {
  id: number;
  title: string;
}

/**
 * Several terminals in one dock, a tab each. Every tab keeps its shell running while another is in front (a hidden terminal is
 * not fitted, so its shell is not shrunk); closing a tab ends its shell. All start in the same folder.
 */
export function TerminalTabs({ client, cwd, scrollback, onEmpty }: Pick<TerminalProps, "client" | "cwd" | "scrollback"> & { onEmpty?: () => void }) {
  const next = useRef(2);
  const [tabs, setTabs] = useState<TerminalTab[]>([{ id: 1, title: "Terminal 1" }]);
  const [active, setActive] = useState(1);

  const add = () => {
    const id = next.current++;
    setTabs((list) => [...list, { id, title: `Terminal ${id}` }]);
    setActive(id);
  };
  const close = (id: number) => {
    const rest = tabs.filter((t) => t.id !== id);
    if (id === active && rest.length > 0) setActive(rest[Math.max(0, tabs.findIndex((t) => t.id === id) - 1)].id);
    setTabs(rest);
    // the last shell is gone: the dock has nothing to show, so the panel closes it (opening Terminal again starts a fresh shell)
    if (rest.length === 0) onEmpty?.();
  };

  return (
    <div className="terminal-tabs">
      <div className="tt-bar" role="tablist" aria-label="Terminals">
        {tabs.map((tab) => (
          <span key={tab.id} className={tab.id === active ? "tt-tab tt-active" : "tt-tab"} role="presentation">
            <button type="button" role="tab" aria-selected={tab.id === active} onClick={() => setActive(tab.id)}>{tab.title}</button>
            <button type="button" className="tt-close" aria-label={`Close ${tab.title}`} title={`Close ${tab.title} and end its shell`} onClick={() => close(tab.id)}><X size={12} aria-hidden="true" /></button>
          </span>
        ))}
        <button type="button" className="tt-new icon-button" aria-label="New terminal" title="New terminal" onClick={add}><Plus size={14} aria-hidden="true" /></button>
      </div>
      <div className="tt-stage">
        {tabs.length === 0 ? <p className="tt-empty">No terminal is open. Use New terminal to start one.</p> : null}
        {tabs.map((tab) => (
          <div key={tab.id} className="tt-pane" role="tabpanel" aria-label={tab.title} hidden={tab.id !== active}>
            <Terminal client={client} cwd={cwd} scrollback={scrollback} />
          </div>
        ))}
      </div>
    </div>
  );
}
