// What the audit page needs from Dream Command's audit log, in plain types. The Rust command `audit_log_read` (through
// Tauri) implements it for the app; tests implement it with a stand-in. The components never see Tauri.

export interface AuditRecord {
  /** The record's place in the chain, counted from 0. */
  seq: number;
  /** When it happened, as its writer gave it. */
  at: string;
  who: string;
  what: string;
  scope: string;
  /** Allow, ask or deny, when the record has a decision. */
  decision: string | null;
  detail: string | null;
  prev: string;
  hash: string;
  /** True for a record before the first break in the chain. After a break nothing is vouched for. */
  verified: boolean;
}

export interface ChainBreak {
  /** The line of the log file, counted from 1. */
  line: number;
  reason: string;
}

export interface Verification {
  ok: boolean;
  /** How many lines are records. */
  records: number;
  /** How many of them come before the first break. */
  verified: number;
  /** Lines that are not records at all: counted, not shown. */
  unreadableLines: number;
  broken: ChainBreak | null;
  /** False: a chain cannot show that its newest records were not removed. */
  newestRecordsChecked: boolean;
}

export interface AuditLogView {
  /** The records that match the search, newest first, as many as the command returns at most. */
  records: AuditRecord[];
  /** How many records the log has. */
  total: number;
  /** How many of them match the search. */
  matched: number;
  /** More matched than `records` holds. */
  truncated: boolean;
  /** The log has less than 1 MiB of room left before the most it may have (64 MiB): it is time to start a new one. */
  full: boolean;
  /** Of the whole log, whatever was searched for. */
  verification: Verification;
}

/** What the owner's repair did (ADR 0019). */
export interface RepairResult {
  /** `unfinishedLine`: the last line had no line ending and was set aside; `brokenChain`: the whole log was kept and a new one started; `fullLog`: the log verified but had under 1 MiB of room left, and the whole log was kept and a new one started. */
  kind: "unfinishedLine" | "brokenChain" | "fullLog";
  /** The name of the file, beside the log, that holds what was set aside or kept. */
  keptFile: string;
  keptBytes: number;
  keptSha256: string;
  /** The record the repair added to the log. */
  record: Omit<AuditRecord, "verified">;
}

export interface AuditLogClient {
  /** `null` is no search. Rejects with an Error carrying the reason. */
  read(query: string | null): Promise<AuditLogView>;
  /** The owner's repair of a log that does not verify. It sends nothing: where the log is, is Rust's to know. Rejects with an Error carrying the reason. */
  repair(): Promise<RepairResult>;
}
