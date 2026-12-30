import { useEffect, useState, type FormEvent } from "react";
import "./AuditLogPanel.css";
import type { AuditLogClient, AuditLogView, RepairResult, Verification } from "./auditLog";
import { tauriAuditLogClient } from "./tauriAuditLog";
import { ExportButton } from "../../shell/ExportButton";
import { Button, Field } from "../../ui";

export interface AuditLogPanelProps {
  /** Defaults to the Rust command. Tests pass a stand-in. */
  client?: AuditLogClient;
}

/** The longest search text the command takes; the input stops there so the owner is not told it was too long afterwards. */
const MAX_QUERY = 200;

const num = (n: number) => n.toLocaleString("en-US");
const count = (n: number, one: string, many: string) => `${num(n)} ${n === 1 ? one : many}`;

/**
 * What the chain check found, in words: never a colour alone, and the limit of the check said whenever it holds. When the
 * last read failed, what is shown is from an earlier read, and says so: a log that could not be read now is not vouched for.
 */
function Chain({ verification, stale }: { verification: Verification; stale: boolean }) {
  const { ok, records, verified, unreadableLines, broken, newestRecordsChecked } = verification;
  const lead = stale ? "Out of date, from the last read that worked: " : "";
  if (!ok && broken !== null) {
    const after = records - verified;
    return (
      <p className="al-chain al-chain-broken" role="alert" aria-label="Chain check">
        {lead}
        <strong>Chain broken at line {broken.line}:</strong> {broken.reason}. {count(verified, "record comes", "records come")} before the break and{" "}
        {verified === 1 ? "is" : "are"} verified;{" "}
        {after === 0 ? "no record that can be read comes after it." : `${after === 1 ? "the 1 record" : `the ${num(after)} records`} from there on ${after === 1 ? "is" : "are"} shown, and not vouched for.`}
        {unreadableLines === 1 ? " 1 line is not a record at all and is not shown." : unreadableLines > 1 ? ` ${num(unreadableLines)} lines are not records at all and are not shown.` : ""}
      </p>
    );
  }
  if (records === 0) {
    return (
      <p className="al-chain" role="status" aria-label="Chain check">
        {lead}Nothing to check yet: the log has no records.
      </p>
    );
  }
  return (
    <p className={stale ? "al-chain" : "al-chain al-chain-ok"} role="status" aria-label="Chain check">
      {lead}
      <strong>Chain verified:</strong> all {count(records, "record is", "records are")} in order, none changed and none missing from the middle.
      {newestRecordsChecked ? "" : " This cannot show whether the newest records were removed, or whether the whole log was written again with a new chain."}
    </p>
  );
}

/**
 * The owner's repair of a log that does not verify, behind a confirmation that says what will happen and that nothing is
 * deleted (ADR 0019). It is shown only for a log that is broken as of the last read that worked.
 */
function Repair({ client, full, onRepaired }: { client: AuditLogClient; full: boolean; onRepaired: (result: RepairResult) => void }) {
  const [step, setStep] = useState<"idle" | "confirm" | "working">("idle");
  const [failure, setFailure] = useState<string | null>(null);

  const run = () => {
    setStep("working");
    setFailure(null);
    client.repair().then(
      (result) => {
        setStep("idle");
        onRepaired(result);
      },
      (error: unknown) => {
        setFailure(error instanceof Error ? error.message : String(error));
        setStep("idle");
      }
    );
  };

  return (
    <div className="al-repair" role="group" aria-label="Repair the audit log">
      {full ? (
        <p>
          The log is nearly full: it has less than 1 MiB of room left of the 64 MiB it may have, and a log that is full refuses what it cannot add, so an approval gate would refuse every request it cannot record. Starting a new log deletes nothing: this one is kept whole in a
          file beside the new one, and the new log's first record says so.
        </p>
      ) : (
        <p>
          While the log does not verify, nothing can be added to it, and an approval gate refuses any request it cannot record, so what it decides is refused until the log is repaired. Repairing it deletes nothing. An unfinished last line is set aside whole in a file beside
          the log and the chain goes on with a record that says so. Any other break keeps the whole log in a file beside the new one and starts a new log whose first record says where the old one failed.
        </p>
      )}
      {step === "idle" ? (
        <Button onClick={() => setStep("confirm")}>
          {full ? "Start a new log…" : "Repair the log…"}
        </Button>
      ) : (
        <div role="alertdialog" aria-label="Confirm the repair">
          <p>{full ? "Start a new audit log now? This one is kept whole, in a file you can open, and the new log says so." : "Repair the audit log now? The break stays on record, in a file you can open, and the repair is written into the log."}</p>
          <div className="al-confirm">
            <Button onClick={run} disabled={step === "working"}>
              {step === "working" ? "Repairing…" : full ? "Start it now" : "Repair now"}
            </Button>
            <Button onClick={() => setStep("idle")} disabled={step === "working"}>
              Cancel
            </Button>
          </div>
        </div>
      )}
      {failure !== null ? (
        <p className="al-error" role="alert">
          The repair did not happen: {failure}. The log is as it was.
        </p>
      ) : null}
    </div>
  );
}

/** What the repair did, in words: shown after it, whether or not the log still needs one, so that it is not lost when the log verifies again. */
function Repaired({ done }: { done: RepairResult }) {
  return (
    <p className="al-quiet" role="status" aria-label="Repair result">
      {done.kind === "fullLog"
        ? `Started a new log: the whole log (${count(done.keptBytes, "byte", "bytes")}, sha-256 ${done.keptSha256}) was kept as ${done.keptFile}.`
        : done.kind === "unfinishedLine"
        ? `Repaired: an unfinished last line of ${count(done.keptBytes, "byte was", "bytes were")} set aside whole in ${done.keptFile} (sha-256 ${done.keptSha256}), and the chain goes on.`
        : `Repaired: the whole log (${count(done.keptBytes, "byte", "bytes")}, sha-256 ${done.keptSha256}) was kept as ${done.keptFile}, and a new log was started.`}
    </p>
  );
}

/** The summary line over the table: how many records, for which search, and whether the list was cut. */
function summary(view: AuditLogView, asked: string | null): string {
  const shown = num(view.records.length);
  if (asked === null) {
    return view.truncated ? `Showing the newest ${shown} of ${count(view.total, "record", "records")}.` : `${count(view.total, "record", "records")}, newest first.`;
  }
  return view.truncated
    ? `Showing the newest ${shown} of ${count(view.matched, "record", "records")} that match "${asked}", out of ${num(view.total)}.`
    : `${count(view.matched, "record matches", "records match")} "${asked}", out of ${num(view.total)}, newest first.`;
}

/**
 * Dream Command's own audit log, read from the file the Rust command reads: who did what, to what, and when, with whether
 * the hash chain vouches for each record. Everything shown is what the log says, as text; a read that fails says why and
 * keeps the last view, marked out of date.
 */
export function AuditLogPanel({ client = tauriAuditLogClient }: AuditLogPanelProps) {
  // what is being typed, and the search that was asked for (a search is made when it is submitted, not as it is typed)
  const [draft, setDraft] = useState("");
  const [submitted, setSubmitted] = useState<string | null>(null);
  const [result, setResult] = useState<{ query: string | null; view: AuditLogView } | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const [tick, setTick] = useState(0);
  const [repaired, setRepaired] = useState<RepairResult | null>(null);

  useEffect(() => {
    let alive = true;
    setReading(true);
    client.read(submitted).then(
      (view) => {
        // an answer for a search or a read that has been replaced is not this screen's
        if (!alive) return;
        setResult({ query: submitted, view });
        setFailure(null);
        setReading(false);
      },
      (error: unknown) => {
        if (!alive) return;
        setFailure(error instanceof Error ? error.message : String(error));
        setReading(false);
      }
    );
    return () => {
      alive = false;
    };
  }, [client, submitted, tick]);

  const search = (event: FormEvent) => {
    event.preventDefault();
    const text = draft.trim();
    setSubmitted(text === "" ? null : text);
  };
  const clear = () => {
    setDraft("");
    setSubmitted(null);
  };

  const view = result?.view ?? null;
  const asked = result?.query ?? null;

  return (
    <section className="audit-panel" aria-label="Audit log">
      <div className="al-head">
        <h2>Audit log</h2>
        <Button onClick={() => setTick((n) => n + 1)} disabled={reading}>
          Refresh
        </Button>
      </div>
      <form className="al-search" role="search" aria-label="Search the audit log" onSubmit={search}>
        <Field label="Search" className="al-field">
          {(control) => <input {...control} type="search" value={draft} maxLength={MAX_QUERY} onChange={(event) => setDraft(event.target.value)} placeholder="who, what, scope, decision, detail or time" />}
        </Field>
        <Button type="submit">Search</Button>
        {submitted !== null || draft !== "" ? (
          <Button onClick={clear}>
            Clear
          </Button>
        ) : null}
      </form>
      {reading ? (
        <p className="al-quiet" role="status" aria-label="Reading">
          {view === null ? "Reading the audit log…" : "Refreshing…"}
        </p>
      ) : null}
      {failure !== null ? (
        <p className="al-error" role="alert">
          {view === null ? `Could not read the audit log: ${failure}` : `Could not refresh: ${failure}. What is shown below is out of date.`}
        </p>
      ) : null}
      {view !== null ? (
        <>
          <Chain verification={view.verification} stale={failure !== null} />
          {(!view.verification.ok || view.full) && failure === null ? <Repair client={client} full={view.verification.ok} onRepaired={(result) => { setRepaired(result); setTick((n) => n + 1); }} /> : null}
          {repaired !== null ? <Repaired done={repaired} /> : null}
          {view.total === 0 && view.verification.unreadableLines > 0 ? (
            <p className="al-quiet">No record in the log could be read.</p>
          ) : view.total === 0 ? (
            <p className="al-quiet">No audit records yet. Approval gate decisions and policy changes are written here as agents run tools.</p>
          ) : view.matched === 0 ? (
            <p className="al-quiet">{`No record matches "${asked ?? ""}". The log has ${count(view.total, "record", "records")}.`}</p>
          ) : (
            <>
              <p className="al-summary" role="status" aria-label="Summary">
                {summary(view, asked)}
              </p>
              <div className="al-export">
                <ExportButton
                  filename={`audit-log-${new Date().toISOString().slice(0, 10)}.csv`}
                  label="Export records"
                  rows={() => [
                    ["seq", "at", "who", "what", "scope", "decision", "detail", "verified"],
                    ...view.records.map((r) => [r.seq, r.at, r.who, r.what, r.scope, r.decision ?? "", r.detail ?? "", r.verified ? "yes" : "no"])
                  ]}
                />
              </div>
              <div className="al-scroll">
                <table className="al-table" aria-label="Audit records">
                  <thead>
                    <tr>
                      <th scope="col">Record</th>
                      <th scope="col">Chain</th>
                      <th scope="col">Time</th>
                      <th scope="col">Who</th>
                      <th scope="col">What</th>
                      <th scope="col">Scope</th>
                      <th scope="col">Decision</th>
                      <th scope="col">Detail</th>
                    </tr>
                  </thead>
                  <tbody>
                    {view.records.map((record, index) => (
                      // keyed by place, not by `seq`: a log that has been tampered with can hold two records with one
                      <tr key={index} data-seq={record.seq} className={record.verified ? undefined : "al-unverified"}>
                        <td>{record.seq}</td>
                        <td>{record.verified ? "verified" : "not verified"}</td>
                        <td>{record.at}</td>
                        <td>{record.who}</td>
                        <td>{record.what}</td>
                        <td>{record.scope}</td>
                        <td>{record.decision ?? "—"}</td>
                        <td className="al-detail">{record.detail ?? "—"}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </>
          )}
        </>
      ) : null}
    </section>
  );
}
