import "./ConnectorsPanel.css";
import type { AdapterStatus } from "../../api/types";
import { AdapterList } from "../AdapterList";

export interface ConnectorsPanelProps {
  adapters: AdapterStatus[];
  /** Why the adapters could not be read, or null when the read worked. A failed read is not an empty list. */
  error: string | null;
}

/**
 * The adapter profiles Dream Studio holds, one row each. The state beside each is what Dream Command's status command
 * derives from the profile (the profile has no state column): "offline" when its role says it is disabled, otherwise
 * "unknown". Nothing here reads any tool, or knows whether one is signed in or reachable.
 */
export function ConnectorsPanel({ adapters, error }: ConnectorsPanelProps) {
  return (
    <section className="connectors-panel" aria-label="Connectors">
      <h2>Connectors</h2>
      <p className="cp-note">Sign in with each tool's own command line. Dream Command stores no tokens.</p>
      {error !== null ? (
        <p className="cp-error" role="alert">
          Could not read the adapters: {error}
        </p>
      ) : (
        <AdapterList adapters={adapters} />
      )}
    </section>
  );
}
