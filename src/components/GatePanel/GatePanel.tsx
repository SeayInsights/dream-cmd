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

/** What each kind of tool is, in the words the owner would use. The keys are the gate's own capability names. */
const KINDS: Record<string, { name: string; what: string }> = {
  read_files: { name: "Read files", what: "Open and read files in the project folder." },
  edit_files: { name: "Change files", what: "Create, edit or delete files." },
  run_commands: { name: "Run commands", what: "Run a command in a terminal." },
  network: { name: "Use the network", what: "Fetch a web page or call a web service." },
  git_commit: { name: "Commit", what: "Record changes in git." },
  git_push: { name: "Push", what: "Send commits to a remote." },
  dream_studio: { name: "Change Dream Studio", what: "Update work orders and tasks." },
  agent_tools: { name: "Manage agents", what: "Add or change agents in this project, as an orchestrator does." },
  connections: { name: "Use connection tools", what: "Use tools that your Connections give the agent." },
  handoffs: { name: "Hand work to another agent", what: "Give a task to another agent in the project." }
};

/** What a decision means for the person, in the words the thread uses. */
const OUTCOME: Record<string, string> = { allow: "Goes ahead", ask: "Asks you", deny: "Refused" };
const OUTCOME_MARK: Record<string, string> = { allow: "✓", ask: "?", deny: "✕" };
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
      <p className="gp-lead">Before an agent uses a tool, the gate decides: go ahead, ask you, or refuse. When it asks, the question appears in the thread and you answer there. Every decision is written to the audit log.</p>
      <ol className="gp-order" aria-label="How the gate decides">
        <li><strong>A rule that refuses always wins.</strong> Nothing here can turn a refusal into a yes.</li>
        <li><strong>Otherwise the profile sets the limit</strong> for each kind of tool, in the table below.</li>
        <li><strong>A rule you kept can only turn an &ldquo;Asks you&rdquo; into &ldquo;Goes ahead&rdquo;.</strong> Those are your &ldquo;Allow always&rdquo; answers, listed under the table.</li>
      </ol>
      {error ? <p className="gp-error" role="alert">{error} <button type="button" onClick={load}>Try again</button></p> : null}
      {notice ? <p className="gp-notice" role="status">{notice}</p> : null}
      {overview?.rules_problem ? <p className="gp-error" role="alert">The rules file cannot be used: {overview.rules_problem}. Nothing was changed.</p> : null}
      {overview?.audit_problem ? <p className="gp-error" role="alert">The audit log has a problem: {overview.audit_problem}</p> : null}
      {overview?.profile ? (
        <>
          <h3>Profile: {words(overview.profile)}</h3>
          <p className="gp-meta">A profile is the starting answer for each kind of tool. Each agent can have its own profile; this one applies to a session with none.</p>
          <table className="gp-table" aria-label="What each kind of tool does">
            <thead><tr><th scope="col">Kind of tool</th><th scope="col">What happens</th></tr></thead>
            <tbody>
              {overview.capabilities.map((row) => (
                <tr key={row.capability}>
                  <th scope="row">{KINDS[row.capability]?.name ?? words(row.capability)}{KINDS[row.capability] ? <span className="gp-meta"> {KINDS[row.capability].what}</span> : null}</th>
                  <td><span className="gp-outcome" data-decision={row.decision}><span aria-hidden="true">{OUTCOME_MARK[row.decision] ?? "?"}</span> {OUTCOME[row.decision] ?? words(row.decision)}</span></td>
                </tr>
              ))}
              {overview.unknown_tools ? <tr><th scope="row">A tool the gate does not recognise<span className="gp-meta"> Anything not listed above.</span></th><td><span className="gp-outcome" data-decision={overview.unknown_tools}><span aria-hidden="true">{OUTCOME_MARK[overview.unknown_tools] ?? "?"}</span> {OUTCOME[overview.unknown_tools] ?? words(overview.unknown_tools)}</span></td></tr> : null}
            </tbody>
          </table>
        </>
      ) : null}
      {overview ? (
        <>
          <h3>Rules you have kept</h3>
          <p className="gp-meta">Made when you answered &ldquo;Allow always&rdquo; to a request. Remove one and the agent asks you again.</p>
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
