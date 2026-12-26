import { useCallback, useEffect, useState, type FormEvent } from "react";
import { tauriVerifiedRunClient } from "./tauriVerifiedRun";
import type {
  VerifiedRunCapabilities,
  VerifiedRunClient,
  VerifiedRunDetail,
  VerifiedRunSummary,
} from "./verifiedRun";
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
  const [checkCmd, setCheckCmd] = useState("");
  const [gateName, setGateName] = useState("");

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
      const checks = checkCmd.trim() ? [checkCmd.trim()] : undefined;
      const started = await client.start({
        repo: folder,
        request: request.trim(),
        provider: provider.trim() || "claude",
        model: model.trim() || "sonnet",
        checks,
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

  const approveGate = async () => {
    if (!selectedId || busy) return;
    setBusy("approve");
    setError(null);
    try {
      const updated = await client.approve(
        selectedId,
        gateName.trim() || undefined,
        detail?.head_hash ? String(detail.head_hash) : undefined
      );
      setDetail(updated);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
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
                <input value={provider} onChange={(e) => setProvider(e.target.value)} disabled={busy !== null} />
              </label>
              <label>
                Model
                <input value={model} onChange={(e) => setModel(e.target.value)} disabled={busy !== null} />
              </label>
            </div>
            <label>
              Check command (optional, id=command)
              <input
                value={checkCmd}
                onChange={(e) => setCheckCmd(e.target.value)}
                placeholder="e.g. unit=npm test"
                disabled={busy !== null}
              />
            </label>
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
              <div className="sr-row">
                <input
                  aria-label="Gate to waive"
                  placeholder="Waivable gate name (optional)"
                  value={gateName}
                  onChange={(e) => setGateName(e.target.value)}
                  disabled={busy !== null}
                />
                <button type="button" onClick={() => void approveGate()} disabled={busy !== null}>
                  Waive gate
                </button>
                <button
                  type="button"
                  onClick={() => void promoteRun()}
                  disabled={busy !== null || !canPromote}
                  title={canPromote ? "Promote via Dream Studio" : "Only a passing verdict can be promoted"}
                >
                  Promote via Studio
                </button>
              </div>
              <pre className="sr-pre">{JSON.stringify(detail, null, 2)}</pre>
            </div>
          ) : null}
        </>
      ) : null}
    </section>
  );
}
