import { useEffect, useRef, useState } from "react";
import type { Agent, AgentsClient } from "../AgentsPanel/agents";
import { tauriAgentsClient } from "../AgentsPanel/tauriAgents";
import type { SessionsClient } from "../SessionsPanel/sessions";
import { tauriSessionsClient } from "../SessionsPanel/tauriSessions";
import { executeWorkflow, type WorkflowRun, type WorkflowStep } from "./workflowEngine";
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

  const startRun = async () => {
    if (!folder || running || steps.length === 0) return;
    const controller = new AbortController();
    abortRef.current = controller;
    await executeWorkflow({
      name: name.trim() || "Workflow",
      steps,
      folder,
      client: sessionsClient,
      agentsClient,
      signal: controller.signal,
      onUpdate: setRun,
    });
    abortRef.current = null;
  };

  const cancelRun = () => {
    abortRef.current?.abort();
  };

  return (
    <section className="workflows-panel" aria-label="Workflows">
      <div className="wf-head">
        <h2>Workflows</h2>
        <div className="wf-head-actions">
          <button type="button" onClick={addStep} disabled={running}>
            Add step
          </button>
          {running ? (
            <button type="button" className="wf-danger" onClick={cancelRun}>
              Cancel run
            </button>
          ) : (
            <button type="button" className="wf-primary" onClick={() => void startRun()} disabled={!folder || steps.length === 0}>
              Run workflow
            </button>
          )}
        </div>
      </div>

      {!folder ? <p className="wf-muted">Open a project folder to run a multi-step workflow.</p> : null}

      <label className="wf-name">
        Workflow name
        <input value={name} onChange={(e) => setName(e.target.value)} disabled={running} />
      </label>

      <div className="wf-steps">
        {steps.map((step, index) => (
          <div className="wf-step-card" key={step.id}>
            <div className="wf-step-head">
              <strong>
                {index + 1}. {step.title}
              </strong>
              <button type="button" onClick={() => removeStep(index)} disabled={running || steps.length <= 1}>
                Remove
              </button>
            </div>
            <div className="wf-step-grid">
              <label>
                Step title
                <input
                  value={step.title}
                  onChange={(e) => updateStep(index, { title: e.target.value })}
                  disabled={running}
                />
              </label>
              <label>
                Agent
                <select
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
                </select>
              </label>
            </div>
            <label>
              Prompt template
              <textarea
                rows={3}
                value={step.promptTemplate}
                onChange={(e) => updateStep(index, { promptTemplate: e.target.value })}
                disabled={running}
              />
            </label>
          </div>
        ))}
      </div>

      {run ? (
        <section className="wf-progress" aria-label="Workflow progress">
          <div className="wf-progress-head">
            <h3>
              Progress: {run.name} ({run.status})
            </h3>
          </div>
          <ol className="wf-progress-list">
            {run.steps.map((s) => (
              <li key={s.stepId} className={`wf-run-step is-${s.status}`}>
                <div className="wf-run-step-head">
                  <strong>{s.title}</strong>
                  <span className="wf-status-pill">{s.status}</span>
                  {s.sessionId && onOpenSession ? (
                    <button type="button" onClick={() => onOpenSession(s.sessionId!)}>
                      Open session
                    </button>
                  ) : null}
                </div>
                {s.error ? <p className="wf-error" role="alert">{s.error}</p> : null}
                {s.output ? <pre className="wf-output">{s.output}</pre> : null}
              </li>
            ))}
          </ol>
        </section>
      ) : null}
    </section>
  );
}
