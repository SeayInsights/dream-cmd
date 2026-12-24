import type { SessionEvent } from "./sessions";

export interface WorkspaceThread {
  thread_id: string;
  title: string;
  workspace_cwd: string;
  created_ms: number;
}

export interface ThreadMember {
  session_id: string;
  attached_after_event_id: number;
}

export interface ThreadEvent {
  id: number;
  event: SessionEvent;
}

export interface ThreadDispatch {
  session_id: string;
  created_session: boolean;
}

/** Typed native commands. Events remain in the supervisor's existing session log. */
export interface ThreadsClient {
  list(cwd: string): Promise<WorkspaceThread[]>;
  create(cwd: string, title: string): Promise<WorkspaceThread>;
  /** Removes the conversation row and its membership. Session logs stay. */
  remove(threadId: string, cwd: string): Promise<void>;
  members(threadId: string, cwd: string, afterSessionId?: string | null): Promise<ThreadMember[]>;
  events(threadId: string, cwd: string, afterId: number, beforeId?: number | null): Promise<ThreadEvent[]>;
  attach(threadId: string, cwd: string, sessionId: string): Promise<number>;
  send(threadId: string, cwd: string, agentId: string, text: string): Promise<ThreadDispatch>;
}
