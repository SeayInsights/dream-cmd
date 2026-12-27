import type { AgentsClient } from "../AgentsPanel/agents";
import type { SessionEvent, SessionsClient } from "../SessionsPanel/sessions";

export type StepStatus = "pending" | "running" | "completed" | "failed" | "skipped";

export interface WorkflowStep {
  id: string;
  title: string;
  agentId?: string;
  backend?: string;
  promptTemplate: string;
  /** Stop and ask the owner before this step starts, showing the prompt it would send. */
  askFirst?: boolean;
}

export interface WorkflowStepRun {
  stepId: string;
  title: string;
  status: StepStatus;
  sessionId?: string;
  renderedPrompt?: string;
  output: string;
  error?: string;
}

export interface WorkflowRun {
  id: string;
  name: string;
  status: "idle" | "running" | "completed" | "failed" | "cancelled";
  steps: WorkflowStepRun[];
}

/**
 * Substitutes `{{prev.output}}` and `{{steps.<id>.output}}` placeholders in a step prompt
 * using outputs produced by earlier steps in the same workflow run.
 */
export function renderStepPrompt(
  template: string,
  prevOutput: string,
  outputsByStepId: Record<string, string>
): string {
  return template
    .replace(/\{\{\s*prev\.output\s*\}\}/g, prevOutput)
    .replace(/\{\{\s*steps\.([a-zA-Z0-9_-]+)\.output\s*\}\}/g, (_, id: string) => outputsByStepId[id] ?? "");
}

function extractOutput(events: SessionEvent[]): string {
  const chunks: string[] = [];
  for (const event of events) {
    if (event.kind.type === "agent_text" && event.kind.text) {
      chunks.push(event.kind.text);
    }
  }
  return chunks.join("").trim();
}

export interface RunWorkflowOptions {
  name: string;
  steps: WorkflowStep[];
  folder: string;
  client: SessionsClient;
  agentsClient?: AgentsClient;
  signal?: AbortSignal;
  onUpdate: (run: WorkflowRun) => void;
  /** Answers a step that asks first: true goes on, false stops the run there (the step and those after it are skipped). Without it a step that asks first is not asked. */
  approve?: (ask: { step: WorkflowStep; index: number; prompt: string }) => Promise<boolean>;
  /** An earlier run of these steps: its completed steps are kept as they were and the run goes on from the first one that is not. */
  resumeFrom?: WorkflowRun;
}

/**
 * Executes a sequence of workflow steps, passing each step's assistant output to subsequent
 * steps via `{{prev.output}}` and `{{steps.<id>.output}}`.
 */
export async function executeWorkflow({
  name,
  steps,
  folder,
  client,
  agentsClient,
  signal,
  onUpdate,
  approve,
  resumeFrom,
}: RunWorkflowOptions): Promise<WorkflowRun> {
  const run: WorkflowRun = {
    id: `wf-${Date.now()}`,
    name,
    status: "running",
    steps: steps.map((s) => ({
      stepId: s.id,
      title: s.title,
      status: "pending",
      output: "",
    })),
  };
  const snapshot = (): WorkflowRun => ({
    ...run,
    steps: run.steps.map((s) => ({ ...s })),
  });
  onUpdate(snapshot());

  let prevOutput = "";
  const outputsByStepId: Record<string, string> = {};

  // a resumed run keeps the steps that were completed, in order, up to the first one that was not
  let first = 0;
  if (resumeFrom) {
    while (first < steps.length && resumeFrom.steps[first]?.stepId === steps[first].id && resumeFrom.steps[first].status === "completed") {
      const kept = resumeFrom.steps[first];
      run.steps[first] = { ...kept };
      prevOutput = kept.output;
      outputsByStepId[steps[first].id] = kept.output;
      first += 1;
    }
  }

  for (let i = first; i < steps.length; i++) {
    if (signal?.aborted) {
      for (let j = i; j < run.steps.length; j++) {
        run.steps[j].status = "skipped";
      }
      run.status = "cancelled";
      onUpdate(snapshot());
      return snapshot();
    }

    const step = steps[i];
    const stepRun = run.steps[i];
    const prompt = renderStepPrompt(step.promptTemplate, prevOutput, outputsByStepId);
    stepRun.renderedPrompt = prompt;
    if (step.askFirst && approve) {
      stepRun.status = "pending";
      onUpdate(snapshot());
      const go = await approve({ step, index: i, prompt });
      if (!go || signal?.aborted) {
        for (let j = i; j < run.steps.length; j++) run.steps[j].status = "skipped";
        run.status = "cancelled";
        onUpdate(snapshot());
        return snapshot();
      }
    }
    stepRun.status = "running";
    onUpdate(snapshot());

    try {
      const started = step.agentId && agentsClient
        ? await agentsClient.start(step.agentId)
        : await client.start(folder, step.backend);
      stepRun.sessionId = started.session_id;
      onUpdate(snapshot());

      const turnEvents = await client.send(started.session_id, prompt);
      let output = extractOutput(turnEvents);
      if (!output) {
        const replayed = await client.replay(started.session_id, 0);
        output = extractOutput(replayed);
      }
      stepRun.output = output;
      stepRun.status = "completed";
      prevOutput = output;
      outputsByStepId[step.id] = output;
      onUpdate(snapshot());
    } catch (err) {
      stepRun.status = "failed";
      stepRun.error = err instanceof Error ? err.message : String(err);
      for (let j = i + 1; j < run.steps.length; j++) {
        run.steps[j].status = "skipped";
      }
      run.status = "failed";
      onUpdate(snapshot());
      return snapshot();
    }
  }

  run.status = "completed";
  onUpdate(snapshot());
  return snapshot();
}
