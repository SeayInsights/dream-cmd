import type { AdapterState, AdapterStatus } from "../../api/types";
import "./AdapterCard.css";

function adapterStateClass(state: AdapterState): string {
  return `state state-${state}`;
}

export interface AdapterCardProps {
  adapter: AdapterStatus;
}

export function AdapterCard({ adapter }: AdapterCardProps) {
  return (
    <div className="panel">
      <div className="panel-heading">
        <div className="adapter-card-meta">
          <strong>{adapter.name}</strong>
          <small>{adapter.scope}</small>
        </div>
        <span className={adapterStateClass(adapter.state)}>{adapter.state}</span>
      </div>
      {adapter.note && <p className="adapter-card-note">{adapter.note}</p>}
    </div>
  );
}
