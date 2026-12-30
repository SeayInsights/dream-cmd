import { useEffect, useRef, useState } from "react";
import type { Agent, AgentsClient } from "../AgentsPanel/agents";
import { tauriAgentsClient } from "../AgentsPanel/tauriAgents";
import type { SessionsClient } from "../SessionsPanel/sessions";
import { tauriSessionsClient } from "../SessionsPanel/tauriSessions";
import { executeWorkflow, type WorkflowRun, type WorkflowStep } from "./workflowEngine";
import { deleteWorkflow, readHistory, readSaved, recordRun, saveWorkflow, type RunRecord, type SavedWorkflow } from "./workflowStore";
import { UndoStrip, useUndo } from "../../shell/UndoStrip";
import { Button, Select } from "../../ui";
import { Wizard } from "../Wizard/Wizard";
import "./WorkflowsPanel.css";

export interface WorkflowsPanelProps {
  folder: string | null;
  sessionsClient?: SessionsClient;
  agentsClient?: AgentsClient;
  onOpenSession?: (sessionId: string) => void;
}

const DEFAULT_STEPS: WorkflowStep[] = [
  {
    id: "plan",
    title: "Plan",
    promptTemplate: "Analyze the task and produce a concise implementation plan.",
  },
  {
    id: "implement",
    title: "Implement",
    promptTemplate: "Implement the following plan:\n\n{{prev.output}}",
  },
  {
    id: "review",
    title: "Review",
    promptTemplate: "Review the implementation and summarize any gaps:\n\n{{prev.output}}",
  },
];

export function WorkflowsPanel({
  folder,
  sessionsClient = tauriSessionsClient,
  agentsClient = tauriAgentsClient,
  onOpenSession,
}: WorkflowsPanelProps) {
  const [name, setName] = useState("Plan → Implement → Review");
  const [steps, setSteps] = useState<WorkflowStep[]>(DEFAULT_STEPS);
  const [agents, setAgents] = useState<Agent[]>([]);
  const [run, setRun] = useState<WorkflowRun | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const [saved, setSaved] = useState<SavedWorkflow[]>(() => readSaved());
  const [chosen, setChosen] = useState("");
  const undo = useUndo();
  const [history, setHistory] = useState<RunRecord[]>(() => readHistory());
  const [viewing, setViewing] = useState<RunRecord | null>(null);
  const [ask, setAsk] = useState<{ title: string; prompt: string; answer: (go: boolean) => void } | null>(null);
  const [note, setNote] = useState<{ tone: "ok" | "error"; words: string } | null>(null);

  useEffect(() => {
    if (!folder) {
      setAgents([]);
      return;
    }
    let alive = true;
    agentsClient.list(folder).then(
      (list) => {
        if (alive) setAgents(list);
      },
      () => {
        if (alive) setAgents([]);
      }
    );
    return () => {
      alive = false;
    };
  }, [folder, agentsClient]);

  const running = run?.status === "running";

  const addStep = () => {
    const idx = steps.length + 1;
    setSteps((cur) => [
      ...cur,
      {
        id: `step-${idx}`,
        title: `Step ${idx}`,
        promptTemplate: "Continue from previous output:\n\n{{prev.output}}",
      },
    ]);
  };

  const updateStep = (index: number, patch: Partial<WorkflowStep>) => {
    setSteps((cur) => cur.map((s, i) => (i === index ? { ...s, ...patch } : s)));
  };

  const removeStep = (index: number) => {
    if (steps.length <= 1) return;
    setSteps((cur) => cur.filter((_, i) => i !== index));
  };

  const startRun = async (resume?: RunRecord) => {
    if (!folder || running || steps.length === 0) return;
    const controller = new AbortController();
    abortRef.current = controller;
    const used = resume ? resume.steps : steps;
    const runName = resume ? resume.run.name : name.trim() || "Workflow";
    if (resume) {
      setSteps(resume.steps);
      setName(resume.run.name);
    }
    setNote(null);
    const finished = await executeWorkflow({
      name: runName,
      steps: used,
      folder,
      client: sessionsClient,
      agentsClient,
      signal: controller.signal,
      onUpdate: setRun,
      resumeFrom: resume?.run,
      approve: ({ step, prompt }) => new Promise<boolean>((resolve) => setAsk({ title: step.title, prompt, answer: (go) => { setAsk(null); resolve(go); } })),
    });
    abortRef.current = null;
    if (!recordRun({ id: finished.id, at: Date.now(), folder, steps: used, run: finished })) setNote({ tone: "error", words: "This run could not be kept in the history: the storage of this window is full or off." });
    setHistory(readHistory());
  };

  const startOver = () => {
    setName("Plan → Implement → Review");
    setSteps(DEFAULT_STEPS);
    setRun(null);
    setNote({ tone: "ok", words: "Started over." });
  };

  const cancelRun = () => {
    ask?.answer(false);
    abortRef.current?.abort();
  };

  const saveCurrent = () => {
    const title = name.trim();
    if (title === "") return;
    // saving over a name that is waiting to be removed keeps it: the removal must not catch the new copy
    undo.undo(`wf:${title}`);
    if (saveWorkflow({ name: title, steps })) {
      setSaved(readSaved());
      setChosen(title);
      setNote({ tone: "ok", words: `Saved "${title}".` });
    } else setNote({ tone: "error", words: "It could not be saved: the storage of this window is full or off." });
  };
  const loadChosen = () => {
    const found = saved.find((w) => w.name === chosen);
    if (!found) return;
    setName(found.name);
    setSteps(found.steps);
    setRun(null);
    setNote({ tone: "ok", words: `Loaded "${found.name}".` });
  };
  const deleteChosen = () => {
    if (chosen === "") return;
    const gone = chosen;
    undo.defer(`wf:${gone}`, `Removed "${gone}".`, () => {
      deleteWorkflow(gone);
      setSaved(readSaved());
    });
    setChosen("");
  };

  return (
    <section className="workflows-panel" aria-label="Workflows">
      <div className="wf-head">
        <h2>Workflows</h2>
      </div>

      <UndoStrip undo={undo} />

      <Wizard
        label="Workflow"
        className="wf-wizard"
        submitLabel="Run workflow"
        canSubmit={Boolean(folder) && !running}
        onSubmit={(event) => { event.preventDefault(); void startRun(); }}
        onCancel={startOver}
        preview={
          <div className="ap-preview wf-preview">
            <strong>{name.trim() || "Unnamed workflow"}</strong>
            <ol>
              {steps.map((step) => <li key={step.id}>{step.title.trim() || step.id}{step.askFirst ? " (pauses for you)" : ""}</li>)}
            </ol>
            <Button onClick={saveCurrent} disabled={running || name.trim() === ""}>Save this workflow</Button>
            {note ? <p role={note.tone === "error" ? "alert" : "status"} className={note.tone === "error" ? "wf-error" : "wf-muted"}>{note.words}</p> : null}
          </div>
        }
        steps={[
          {
            id: "goal", title: "Goal", hint: "Name the workflow, or start from one you saved. It runs in the open project folder.", ready: name.trim() !== "",
            summary: [{ label: "Name", value: name.trim() || "Unnamed" }, { label: "Runs in", value: folder ?? "No folder open" }],
            content: (
              <>
                {!folder ? <p className="wf-muted">Open a project folder to run a multi-step workflow.</p> : null}
                <label className="wf-name">
                  Workflow name
                  <input value={name} onChange={(e) => setName(e.target.value)} disabled={running} />
                </label>
                <div className="wf-saved" role="group" aria-label="Saved workflows">
                  <label>
                    Saved workflows
                    <Select value={chosen} onChange={(e) => setChosen(e.target.value)} disabled={running}>
                      <option value="">{saved.every((w) => undo.isHeld(`wf:${w.name}`)) ? "None saved yet" : "Choose one"}</option>
                      {saved.filter((w) => !undo.isHeld(`wf:${w.name}`)).map((w) => <option key={w.name} value={w.name}>{w.name}</option>)}
                    </Select>
                  </label>
                  <Button onClick={loadChosen} disabled={running || chosen === ""}>Load</Button>
                  <Button onClick={deleteChosen} disabled={running || chosen === ""}>Delete</Button>
                </div>
              </>
            ),
          },
          {
            id: "steps", title: "Steps", hint: "Each step goes to one agent and can use what the step before it produced.", ready: steps.length > 0,
            summary: [{ label: "Steps", value: steps.map((step) => step.title.trim() || step.id).join(" → ") }],
            content: (
              <>
                <details className="wf-help">
                  <summary>Using an earlier step's answer in a prompt</summary>
                  <p>Write <code>{"{{prev.output}}"}</code> to put in the answer of the step just before this one, or <code>{"{{steps.<id>.output}}"}</code> for the answer of any earlier step, using the id shown on its card (for example <code>{"{{steps.plan.output}}"}</code>).</p>
                </details>
                <div className="wf-steps">
                  {steps.map((step, index) => (
                    <div className="wf-step-card" key={step.id}>
                      <div className="wf-step-head">
                        <strong>
                          {index + 1}. {step.title} <code className="wf-id">{step.id}</code>
                        </strong>
                        <Button onClick={() => removeStep(index)} disabled={running || steps.length <= 1}>
                          Remove
                        </Button>
                      </div>
                      <div className="wf-step-grid">
                        <label>
                          Step title
                          <input value={step.title} onChange={(e) => updateStep(index, { title: e.target.value })} disabled={running} />
                        </label>
                        <label>
                          Agent
                          <Select
                            aria-label={`Agent for ${step.title}`}
                            value={step.agentId ?? ""}
                            onChange={(e) => updateStep(index, { agentId: e.target.value || undefined })}
                            disabled={running}
                          >
                            <option value="">Default provider</option>
                            {agents.map((a) => (
                              <option key={a.id} value={a.id}>
                                {a.name} ({a.backend})
                              </option>
                            ))}
                          </Select>
                        </label>
                      </div>
                      <label>
                        Prompt template
                        <textarea rows={3} value={step.promptTemplate} onChange={(e) => updateStep(index, { promptTemplate: e.target.value })} disabled={running} />
                      </label>
                    </div>
                  ))}
                </div>
                <Button onClick={addStep} disabled={running}>Add step</Button>
              </>
            ),
          },
          {
            id: "checkpoints", title: "Checkpoints", hint: "Choose the steps that wait for you. You see the prompt first and can start the step or stop the run.",
            summary: [{ label: "Pauses for you", value: steps.filter((step) => step.askFirst).map((step) => step.title.trim() || step.id).join(", ") || "Nowhere" }],
            content: (
              <div className="wf-steps">
                {steps.map((step) => (
                  <div className="wf-step-card" key={step.id}>
                    <strong>{step.title}</strong>
                    <label className="wf-ask-first">
                      <input type="checkbox" checked={step.askFirst === true} onChange={(e) => updateStep(steps.indexOf(step), { askFirst: e.target.checked })} disabled={running} />
                      Ask me before this step starts
                    </label>
                  </div>
                ))}
              </div>
            ),
          },
        ]}
      />

      {ask ? (
        <div role="alertdialog" aria-label="Approve this step" className="wf-ask">
          <p><strong>{ask.title}</strong> is about to start. This is the prompt it will send:</p>
          <pre className="wf-output">{ask.prompt}</pre>
          <Button variant="primary" onClick={() => ask.answer(true)}>Start this step</Button>
          <Button variant="danger" onClick={() => ask.answer(false)}>Stop here</Button>
        </div>
      ) : null}

      {run ? (
        <section className="wf-progress" aria-label="Workflow progress">
          <div className="wf-progress-head">
            <h3>
              Progress: {run.name} ({run.status})
            </h3>
            {running ? <Button variant="danger" onClick={cancelRun}>Cancel run</Button> : null}
          </div>
          <ol className="wf-progress-list">
            {run.steps.map((s) => (
              <li key={s.stepId} className={`wf-run-step is-${s.status}`}>
                <div className="wf-run-step-head">
                  <strong>{s.title}</strong>
                  <span className="wf-status-pill">{s.status}</span>
                  {s.sessionId && onOpenSession ? (
                    <Button onClick={() => onOpenSession(s.sessionId!)}>
                      Open session
                    </Button>
                  ) : null}
                </div>
                {s.error ? <p className="wf-error" role="alert">{s.error}</p> : null}
                {s.output ? <pre className="wf-output">{s.output}</pre> : null}
              </li>
            ))}
          </ol>
        </section>
      ) : null}
      <details className="wf-history" open={history.length > 0 && !run}>
        <summary>Earlier runs ({history.length})</summary>
        {history.length === 0 ? <p className="wf-muted">Finished runs are kept here, on this computer.</p> : (
          <ul aria-label="Earlier runs">
            {history.map((record) => (
              <li key={record.id}>
                <strong>{record.run.name}</strong> <span className="wf-status-pill">{record.run.status}</span>{" "}
                <time dateTime={new Date(record.at).toISOString()}>{new Date(record.at).toLocaleString()}</time>
                <Button onClick={() => setViewing(viewing?.id === record.id ? null : record)}>{viewing?.id === record.id ? "Hide" : "View"}</Button>
                {record.run.status === "failed" || record.run.status === "cancelled" ? (
                  <Button disabled={running || !folder || record.folder !== folder} title={record.folder !== folder ? "This run was in another folder" : "Go on from the first step that did not finish"} onClick={() => void startRun(record)}>Resume</Button>
                ) : null}
                {viewing?.id === record.id ? (
                  <ol className="wf-progress-list">
                    {record.run.steps.map((s) => (
                      <li key={s.stepId} className={`wf-run-step is-${s.status}`}>
                        <strong>{s.title}</strong> <span className="wf-status-pill">{s.status}</span>
                        {s.error ? <p className="wf-error">{s.error}</p> : null}
                        {s.output ? <pre className="wf-output">{s.output}</pre> : null}
                      </li>
                    ))}
                  </ol>
                ) : null}
              </li>
            ))}
          </ul>
        )}
      </details>
    </section>
  );
}
