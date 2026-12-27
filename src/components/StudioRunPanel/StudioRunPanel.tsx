import { useCallback, useEffect, useState, type FormEvent } from "react";
import { tauriVerifiedRunClient } from "./tauriVerifiedRun";
import type {
  VerifiedRunCapabilities,
  VerifiedRunClient,
  VerifiedRunDetail,
  VerifiedRunSummary,
} from "./verifiedRun";
import { describeItem } from "./describe";
import "./StudioRunPanel.css";

export interface StudioRunPanelProps {
  folder: string | null;
  client?: VerifiedRunClient;
}

export function StudioRunPanel({ folder, client = tauriVerifiedRunClient }: StudioRunPanelProps) {
  const [caps, setCaps] = useState<VerifiedRunCapabilities | null>(null);
  const [runs, setRuns] = useState<VerifiedRunSummary[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<VerifiedRunDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  const [request, setRequest] = useState("");
  const [provider, setProvider] = useState("claude");
  const [model, setModel] = useState("sonnet");
  const [checks, setChecks] = useState<Array<{ id: string; command: string }>>([{ id: "", command: "" }]);
  const [waiving, setWaiving] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    setError(null);
    try {
      const c = await client.capabilities();
      setCaps(c);
      if (c.available && c.supported) {
        const list = await client.list();
        setRuns(list);
      } else {
        setRuns([]);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, [client]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const inspectRun = async (runId: string) => {
    setSelectedId(runId);
    setBusy("show");
    setError(null);
    try {
      const d = await client.show(runId);
      setDetail(d);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
    }
  };

  const startRun = async (e: FormEvent) => {
    e.preventDefault();
    if (!folder || !request.trim() || busy) return;
    setBusy("start");
    setError(null);
    try {
      const filled = checks.filter((c) => c.command.trim() !== "").map((c, i) => `${c.id.trim() || `check${i + 1}`}=${c.command.trim()}`);
      const started = await client.start({
        repo: folder,
        request: request.trim(),
        provider: provider.trim() || "claude",
        model: model.trim() || "sonnet",
        checks: filled.length > 0 ? filled : undefined,
      });
      setRequest("");
      setDetail(started);
      if (started.run_id) setSelectedId(String(started.run_id));
      const list = await client.list();
      setRuns(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
    }
  };

  const approveGate = async (gate: string) => {
    if (!selectedId || busy) return;
    setBusy("approve");
    setError(null);
    try {
      const updated = await client.approve(
        selectedId,
        gate,
        detail?.head_hash ? String(detail.head_hash) : undefined
      );
      setDetail(updated);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
      setWaiving(null);
    }
  };

  const promoteRun = async () => {
    if (!selectedId || busy) return;
    setBusy("promote");
    setError(null);
    try {
      const updated = await client.promote(
        selectedId,
        detail?.head_hash ? String(detail.head_hash) : undefined
      );
      setDetail(updated);
      const list = await client.list();
      setRuns(list);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
    }
  };

  const providers = Object.keys(caps?.data?.providers ?? {}).filter((p) => !(p in (caps?.data?.providers_not_implemented ?? {})));
  const gaps = caps?.data?.coverage_gaps ?? [];
  const notImpl = caps?.data?.providers_not_implemented ?? {};
  const verdict = detail?.verdict ? String(detail.verdict) : null;
  const canPromote = verdict === "pass" || verdict === "passed";

  return (
    <section className="studio-run-panel" aria-label="Studio verified runs">
      <div className="sr-head">
        <h2>Studio Verified Runs</h2>
        <button type="button" onClick={() => void refresh()} disabled={busy !== null}>
          Refresh
        </button>
      </div>

      {error ? <p className="sr-error" role="alert">{error}</p> : null}
      {!caps && !error ? <p className="sr-muted">Checking Dream Studio verified-run interface…</p> : null}

      {caps && (!caps.available || !caps.supported) ? (
        <div className="sr-card" role="status">
          <strong>Dream Studio verified runs unavailable</strong>
          <p className="sr-muted">
            {caps.reason ?? "Dream Studio is not installed or its verified-run interface is unsupported."}
          </p>
          <p className="sr-muted">Native Dream Command sessions remain available.</p>
        </div>
      ) : null}

      {caps && caps.available && caps.supported ? (
        <>
          {gaps.length > 0 || Object.keys(notImpl).length > 0 ? (
            <div className="sr-card">
              <strong>Provider coverage & gaps</strong>
              <ul className="sr-list">
                {gaps.map((g, i) => (
                  <li key={i}>{g}</li>
                ))}
                {Object.entries(notImpl).map(([p, msg]) => (
                  <li key={p}>
                    <strong>{p}:</strong> {msg}
                  </li>
                ))}
              </ul>
            </div>
          ) : null}

          <form className="sr-card sr-form" onSubmit={(e) => void startRun(e)}>
            <strong>Start Studio-managed run</strong>
            {!folder ? <p className="sr-muted">Open a project folder to start a verified run.</p> : null}
            <label>
              Task request
              <textarea
                rows={2}
                value={request}
                onChange={(e) => setRequest(e.target.value)}
                placeholder="Describe the verified change..."
                disabled={!folder || busy !== null}
              />
            </label>
            <div className="sr-row">
              <label>
                Provider
                {providers.length > 0 ? (
                  <select value={providers.includes(provider) ? provider : providers[0]} onChange={(e) => setProvider(e.target.value)} disabled={busy !== null}>
                    {providers.map((p) => <option key={p} value={p}>{p}</option>)}
                  </select>
                ) : (
                  <input value={provider} onChange={(e) => setProvider(e.target.value)} disabled={busy !== null} />
                )}
              </label>
              <label>
                Model
                <input list="sr-models" value={model} onChange={(e) => setModel(e.target.value)} disabled={busy !== null} />
                <datalist id="sr-models">
                  <option value="sonnet" />
                  <option value="opus" />
                  <option value="haiku" />
                </datalist>
              </label>
            </div>
            <fieldset className="sr-checks">
              <legend>Checks to run (optional)</legend>
              {checks.map((check, index) => (
                <div className="sr-row" key={index}>
                  <label>
                    Check name
                    <input value={check.id} onChange={(e) => setChecks((list) => list.map((c, i) => (i === index ? { ...c, id: e.target.value } : c)))} placeholder="unit" disabled={busy !== null} />
                  </label>
                  <label>
                    Command
                    <input value={check.command} onChange={(e) => setChecks((list) => list.map((c, i) => (i === index ? { ...c, command: e.target.value } : c)))} placeholder="npm test" disabled={busy !== null} />
                  </label>
                  <button type="button" onClick={() => setChecks((list) => (list.length === 1 ? [{ id: "", command: "" }] : list.filter((_, i) => i !== index)))} disabled={busy !== null} aria-label={`Remove check ${index + 1}`}>Remove</button>
                </div>
              ))}
              <button type="button" onClick={() => setChecks((list) => [...list, { id: "", command: "" }])} disabled={busy !== null}>Add a check</button>
            </fieldset>
            <button type="submit" disabled={!folder || !request.trim() || busy !== null}>
              {busy === "start" ? "Starting…" : "Start verified run"}
            </button>
          </form>

          <div className="sr-card">
            <strong>Recorded runs ({runs.length})</strong>
            {runs.length === 0 ? (
              <p className="sr-muted">No Studio-managed runs recorded yet.</p>
            ) : (
              <ul className="sr-run-list">
                {runs.map((r) => (
                  <li key={r.run_id}>
                    <button
                      type="button"
                      className={selectedId === r.run_id ? "is-selected" : ""}
                      onClick={() => void inspectRun(r.run_id)}
                    >
                      <span>{r.run_id}</span>
                      <small>
                        {r.status ?? "unknown"}
                        {r.verdict ? ` · ${r.verdict}` : ""}
                      </small>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>

          {detail ? (
            <div className="sr-card" aria-label="Run details">
              <strong>
                Run {selectedId ?? detail.run_id ?? ""} {verdict ? `(${verdict})` : ""}
              </strong>
              <p className="sr-muted">
                Approvals and branch promotion are answered only through Dream Studio.
              </p>
              <dl className="sr-summary">
                <div><dt>Status</dt><dd>{detail.status ?? "unknown"}</dd></div>
                <div><dt>Verdict</dt><dd>{verdict ?? "none yet"}</dd></div>
                {typeof detail.branch === "string" ? <div><dt>Branch</dt><dd>{detail.branch}</dd></div> : null}
                {detail.head_hash ? <div><dt>Record</dt><dd><code>{String(detail.head_hash).slice(0, 12)}</code></dd></div> : null}
              </dl>
              <div className="sr-gates" role="group" aria-label="Gates">
                <strong>Gates that can be waived</strong>
                {(detail.waivable_gates ?? []).length === 0 ? <p className="sr-muted">None: nothing in this run is waiting to be waived.</p> : (
                  <ul className="sr-list">
                    {(detail.waivable_gates ?? []).map((gate) => (
                      <li key={gate}>
                        <code>{gate}</code>{" "}
                        {waiving === gate ? (
                          <span role="alertdialog" aria-label={`Confirm waiving ${gate}`}>
                            Waive <strong>{gate}</strong>? Dream Studio records that it was waived, by you, and the run goes on without it passing.{" "}
                            <button type="button" onClick={() => void approveGate(gate)} disabled={busy !== null}>Waive {gate}</button>
                            <button type="button" onClick={() => setWaiving(null)}>Keep it</button>
                          </span>
                        ) : <button type="button" onClick={() => setWaiving(gate)} disabled={busy !== null}>Waive</button>}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
              <div className="sr-row">
                <button
                  type="button"
                  onClick={() => void promoteRun()}
                  disabled={busy !== null || !canPromote}
                  title={canPromote ? "Promote via Dream Studio" : "Only a passing verdict can be promoted"}
                >
                  Promote via Studio
                </button>
              </div>
              {(["checks", "events", "evidence"] as const).map((key) => {
                const items = detail[key];
                return Array.isArray(items) && items.length > 0 ? (
                  <section key={key} aria-label={key}>
                    <strong>{key === "checks" ? "Checks" : key === "events" ? "What happened" : "Evidence"} ({items.length})</strong>
                    <ul className="sr-list">{items.map((item, i) => <li key={i}>{describeItem(item)}</li>)}</ul>
                  </section>
                ) : null;
              })}
              <details>
                <summary>The whole record</summary>
                <pre className="sr-pre">{JSON.stringify(detail, null, 2)}</pre>
              </details>
            </div>
          ) : null}
        </>
      ) : null}
    </section>
  );
}
