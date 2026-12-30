import { useEffect, useState } from "react";
import { Button } from "../../ui";
import { formatBytes, tauriDiagnosticsClient, type DiagnosticsClient, type DiagnosticsReport } from "../../api/diagnostics";

const words = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** Where Dream Command keeps what it writes, how big that is, what it does not do, and a file to send when something breaks. */
export function DataPage({ client = tauriDiagnosticsClient }: { client?: DiagnosticsClient }) {
  const [report, setReport] = useState<DiagnosticsReport | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);

  useEffect(() => {
    let stale = false;
    client.report().then((found) => { if (!stale) setReport(found); }, (error) => { if (!stale) setProblem(`This is available in the desktop app. (${words(error)})`); });
    return () => { stale = true; };
  }, [client]);

  const exportBundle = () => {
    setProblem(null);
    setSaved(null);
    client.exportBundle().then((path) => setSaved(path), (error) => setProblem(words(error)));
  };

  return (
    <section className="account-page" aria-label="Data and privacy">
      <p className="account-note">Dream Command keeps what it writes in these folders. Removing the app does not remove them; delete the folders to remove the data.</p>
      {report ? (
        <>
          <p className="account-note">Dream Command {report.app_version} on {report.os} ({report.arch})</p>
          <ul className="account-list">
            {report.places.map((place) => (
              <li key={place.name}>
                <strong>{place.name}</strong>: {place.exists ? formatBytes(place.bytes) : "not created yet"}
                <br />
                <code>{place.path}</code>
              </li>
            ))}
          </ul>
        </>
      ) : null}
      <p className="account-note">
        Passwords and tokens you save go in the system keychain, not in these folders. Dream Command has no analytics of its own and sends nothing to its makers.
        It talks to the services you set up yourself: the agent programs you signed in to, the connections you add, and GitHub when you open a pull request.
        Dream Studio's own database is only read.
      </p>
      <Button onClick={exportBundle}>Save diagnostics to a file</Button>
      <p className="account-note">The file has the versions, the folder sizes above and the end of the log. It is saved where you choose and is not sent anywhere. Read it before you share it: the log names folders and projects.</p>
      {saved ? <p className="account-note" role="status">Saved to {saved}</p> : null}
      {problem ? <p className="account-error" role="alert">{problem}</p> : null}
    </section>
  );
}
