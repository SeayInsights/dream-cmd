import type { WorkOrderGraph, WorkOrderGraphClient } from "./workOrderGraph";

// A stand-in for the Rust command, used by the panel's tests. It hands back the graph a test gave it for a project,
// records what the panel asked for, and lets a test hold a request open and release it later (to test what happens
// when the answer for a project the owner has since left arrives).
export class FakeWorkOrderGraphClient implements WorkOrderGraphClient {
  readonly calls: string[] = [];
  private graphs = new Map<string, WorkOrderGraph | Error>();
  private holds: Array<Promise<void>> = [];

  constructor(graphs: Record<string, WorkOrderGraph | Error> = {}) {
    for (const [project, graph] of Object.entries(graphs)) this.graphs.set(project, graph);
  }

  set(project: string, graph: WorkOrderGraph | Error): void {
    this.graphs.set(project, graph);
  }

  /** Makes the next request that has not been made yet wait until the returned function is called. */
  holdNext(): () => void {
    let release: () => void = () => {};
    this.holds.push(new Promise<void>((resolve) => (release = resolve)));
    return release;
  }

  async graph(projectId: string): Promise<WorkOrderGraph> {
    this.calls.push(projectId);
    const gate = this.holds.shift();
    const found = this.graphs.get(projectId);
    if (gate) await gate;
    if (found === undefined) throw new Error(`project ${projectId} not found in Dream Studio`);
    if (found instanceof Error) throw found;
    return found;
  }
}
