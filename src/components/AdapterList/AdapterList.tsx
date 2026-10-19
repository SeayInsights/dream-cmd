import type { AdapterStatus } from "../../api/types";
import { AdapterCard } from "../AdapterCard";

export interface AdapterListProps {
  adapters: AdapterStatus[];
}

export function AdapterList({ adapters }: AdapterListProps) {
  if (adapters.length === 0) {
    return <p className="adapter-list-empty">No adapters registered in Dream Studio.</p>;
  }

  return (
    <div className="adapter-list">
      {adapters.map((adapter) => (
        <AdapterCard key={adapter.id} adapter={adapter} />
      ))}
    </div>
  );
}
