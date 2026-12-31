import { useState } from "react";
import { X } from "lucide-react";
import { IconButton } from "../ui";

/**
 * Shown when no Dream Studio database was found. The app does not need it for folders, chats or agents, so this says
 * what is missing and what still works, and can be closed. It lives in the status bar's empty right side, so it never
 * covers a control; the longer text and the details open above it only when asked for, and close again.
 */
export function FirstRunNotice({ detail }: { detail: string }) {
  const [open, setOpen] = useState(true);
  if (!open) return null;
  return (
    <div className="first-run-note" role="status" aria-label="Dream Studio is not connected">
      <details>
        <summary><strong>Dream Studio is not connected.</strong> <span className="frn-short">Folders, chats and agents still work.</span></summary>
        <div className="frn-more">
          <p>You can still open a folder and chat with an agent. Install Dream Studio and restart to see projects, work orders and the board.</p>
          <code>{detail}</code>
        </div>
      </details>
      <IconButton label="Dismiss the Dream Studio notice" onClick={() => setOpen(false)}><X size={14} /></IconButton>
    </div>
  );
}
