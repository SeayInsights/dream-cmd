import { useCallback, useEffect, useState } from "react";
import "./GatePanel.css";
import type { GateClient, GateOverview } from "./gate";
import { tauriGateClient } from "./tauriGate";
import { Skeleton } from "../../shell/Skeleton";

export interface GatePanelProps {
  /** Defaults to the Rust commands. Tests pass a stand-in. */
  client?: GateClient;
  /** Takes the owner to the audit log, where every decision the gate made is written. */
  onOpenAudit?: () => void;
}

const words = (text: string) => text.replace(/_/g, " ");
const errorText = (reason: unknown) => (reason instanceof Error ? reason.message : String(reason));

/** The gate's state in plain words: which profile is in force, what each kind of tool does, and the rules the owner has kept. */
export function GatePanel({ client = tauriGateClient, onOpenAudit }: GatePanelProps) {
  const [overview, setOverview] = useState<GateOverview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const load = useCallback(() => {
    client.overview().then((next) => { setOverview(next); setError(null); }, (reason) => setError(errorText(reason)));
  }, [client]);
  useEffect(load, [load]);

  const remove = async (id: string) => {
    setBusy(id);
    setNotice(null);
    try {
      await client.removeAllowRule(id);
      setNotice("The rule is removed. The agent will ask you again next time.");
      load();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(null);
    }
  };

  return (
    <section className="gate-panel" aria-label="Approval gate">
      <header className="gp-head">
        <h2>Approval gate</h2>
        {onOpenAudit ? <button type="button" onClick={onOpenAudit}>Open the audit log</button> : null}
      </header>
      <p className="gp-lead">This is how Dream Command decides whether an agent may use a tool. You answer requests in the thread; every decision is written to the audit log.</p>
      {error ? <p className="gp-error" role="alert">{error} <button type="button" onClick={load}>Try again</button></p> : null}
      {notice ? <p className="gp-notice" role="status">{notice}</p> : null}
      {overview?.rules_problem ? <p className="gp-error" role="alert">The rules file cannot be used: {overview.rules_problem}. Nothing was changed.</p> : null}
      {overview?.audit_problem ? <p className="gp-error" role="alert">The audit log has a problem: {overview.audit_problem}</p> : null}
      {overview?.profile ? (
        <>
          <h3>Profile: {words(overview.profile)}</h3>
          <table className="gp-table" aria-label="What each kind of tool does">
            <thead><tr><th scope="col">Kind of tool</th><th scope="col">Decision</th></tr></thead>
            <tbody>
              {overview.capabilities.map((row) => <tr key={row.capability}><th scope="row">{words(row.capability)}</th><td>{words(row.decision)}</td></tr>)}
              {overview.unknown_tools ? <tr><th scope="row">a tool not recognised</th><td>{words(overview.unknown_tools)}</td></tr> : null}
            </tbody>
          </table>
        </>
      ) : null}
      {overview ? (
        <>
          <h3>Rules you have kept</h3>
          {overview.rules.length === 0 ? <p className="gp-empty">No rules. Every request that is not allowed by the profile asks you.</p> : (
            <ul className="gp-rules">
              {overview.rules.map((rule) => (
                <li key={rule.id}>
                  <span><strong>{words(rule.decision)}</strong> {rule.target} <span className="gp-meta">({rule.scope}, set by {rule.set_by})</span></span>
                  {rule.decision === "allow" ? <button type="button" aria-label={`Remove the rule: allow ${rule.target}`} disabled={busy !== null} onClick={() => void remove(rule.id)}>Remove</button> : <span className="gp-meta">Cannot be removed here</span>}
                </li>
              ))}
            </ul>
          )}
        </>
      ) : error ? null : <Skeleton label="Loading the gate…" />}
    </section>
  );
}
