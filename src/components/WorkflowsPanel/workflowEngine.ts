import type { AgentsClient } from "../AgentsPanel/agents";
import type { SessionEvent, SessionsClient } from "../SessionsPanel/sessions";

export type StepStatus = "pending" | "running" | "completed" | "failed" | "skipped";

export interface WorkflowStep {
  id: string;
  title: string;
  agentId?: string;
  backend?: string;
  promptTemplate: string;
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

  for (let i = 0; i < steps.length; i++) {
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
    stepRun.status = "running";
    stepRun.renderedPrompt = prompt;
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
