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
    <section className="connectors-panel" aria-label="Studio adapters">
      <h2>Studio adapters</h2>
      <p className="cp-note">Read-only Dream Studio integration profiles. Create agents in Agents and manage tool access in Connections. Provider sign-in is checked by the provider CLI.</p>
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
