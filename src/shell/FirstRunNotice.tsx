import { useState } from "react";
import { X } from "lucide-react";
import { IconButton } from "../ui";

/**
 * Shown when no Dream Studio database was found. The app does not need it for folders, chats or agents, so this says
 * what is missing and what still works, and can be closed.
 */
export function FirstRunNotice({ detail }: { detail: string }) {
  const [open, setOpen] = useState(true);
  if (!open) return null;
  return (
    <div className="first-run-note" role="status" aria-label="Dream Studio is not connected">
      <div>
        <strong>Dream Studio is not connected.</strong>
        <p>You can still open a folder and chat with an agent. Install Dream Studio and restart to see projects, work orders and the board.</p>
        <details><summary>Details</summary><code>{detail}</code></details>
      </div>
      <IconButton label="Dismiss the Dream Studio notice" onClick={() => setOpen(false)}><X size={15} /></IconButton>
    </div>
  );
}
