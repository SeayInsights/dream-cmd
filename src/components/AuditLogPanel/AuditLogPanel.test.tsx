// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { AuditLogView, AuditRecord, RepairResult, Verification } from "./auditLog";
import { AuditLogPanel } from "./AuditLogPanel";
import { FakeAuditLogClient } from "./fakeAuditLog";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

const record = (seq: number, over: Partial<AuditRecord> = {}): AuditRecord => ({
  seq,
  at: `2026-11-19T12:${String(seq).padStart(2, "0")}:00Z`,
  who: "owner",
  what: "policy.change",
  scope: "project:demo",
  decision: "deny",
  detail: `detail ${seq}`,
  prev: "0".repeat(64),
  hash: "a".repeat(64),
  verified: true,
  ...over
});
const ok = (records: number, over: Partial<Verification> = {}): Verification => ({ ok: true, records, verified: records, unreadableLines: 0, broken: null, newestRecordsChecked: false, ...over });
/** A view of `count` records, newest first, as the command returns them. */
const view = (count: number, over: Partial<AuditLogView> = {}): AuditLogView => ({
  records: Array.from({ length: count }, (_, i) => record(count - 1 - i)),
  total: count,
  matched: count,
  truncated: false, full: false,
  verification: ok(count),
  ...over
});
const empty = (): AuditLogView => view(0);

const rows = () => screen.queryAllByRole("row").filter((row) => row.hasAttribute("data-seq"));
const seqs = () => rows().map((row) => row.getAttribute("data-seq"));
const chain = () => screen.getByLabelText("Chain check");
const typeAndSearch = (text: string) => {
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: text } });
  fireEvent.click(screen.getByRole("button", { name: /^search$/i }));
};

describe("AuditLogPanel", () => {
  it("reads the log when it opens, with no search, and says it is reading while it waits", async () => {
    const client = new FakeAuditLogClient(view(1));
    const release = client.holdNext();
    render(<AuditLogPanel client={client} />);
    expect(screen.getByLabelText("Reading").textContent).toMatch(/reading the audit log/i);
    expect(client.calls).toEqual([null]);
    release();
    await settle();
    expect(screen.queryByLabelText("Reading")).toBeNull();
  });

  it("says plainly that a log with no records has none, and why: nothing writes to it yet", async () => {
    render(<AuditLogPanel client={new FakeAuditLogClient(empty())} />);
    await settle();
    expect(screen.getByText(/no audit records yet/i).textContent).toMatch(/nothing in dream command writes to this log so far/i);
    expect(chain().textContent).toMatch(/nothing to check yet/i);
    expect(screen.queryByRole("table")).toBeNull();
    // it does not call an empty log verified
    expect(screen.queryByText(/chain verified/i)).toBeNull();
  });

  it("says the chain is verified in words, and that the check cannot show whether the newest records were removed", async () => {
    render(<AuditLogPanel client={new FakeAuditLogClient(view(3))} />);
    await settle();
    expect(chain().textContent).toContain("Chain verified:");
    expect(chain().textContent).toMatch(/all 3 records are in order, none changed and none missing from the middle/i);
    expect(chain().textContent).toMatch(/cannot show whether the newest records were removed/i);
    expect(chain().getAttribute("role")).toBe("status");
  });

  it("leaves that sentence out only when the data says the newest records were checked", async () => {
    render(<AuditLogPanel client={new FakeAuditLogClient(view(2, { verification: ok(2, { newestRecordsChecked: true }) }))} />);
    await settle();
    expect(chain().textContent).toContain("Chain verified:");
    expect(chain().textContent).not.toMatch(/newest records were removed/i);
  });

  it("says a broken chain is broken, as an alert, where, why, and how much of the log is not vouched for", async () => {
    const records = [record(4, { verified: false }), record(3, { verified: false }), record(1), record(0)];
    const broken: AuditLogView = {
      records,
      total: 4,
      matched: 4,
      truncated: false, full: false,
      verification: { ok: false, records: 4, verified: 2, unreadableLines: 0, broken: { line: 3, reason: "records are missing or reordered here: record 2 was expected, and this is record 3" }, newestRecordsChecked: false }
    };
    render(<AuditLogPanel client={new FakeAuditLogClient(broken)} />);
    await settle();
    expect(chain().getAttribute("role")).toBe("alert");
    expect(chain().textContent).toContain("Chain broken at line 3:");
    expect(chain().textContent).toContain("records are missing or reordered here");
    expect(chain().textContent).toMatch(/2 records come before the break and are verified/);
    expect(chain().textContent).toMatch(/the 2 records from there on are shown, and not vouched for/);
    expect(screen.queryByText(/chain verified/i)).toBeNull();
    // each record says for itself whether it is vouched for, in a column and not only in a colour
    const chainColumn = rows().map((row) => [row.getAttribute("data-seq"), (row as HTMLTableRowElement).cells[1].textContent]);
    expect(chainColumn).toEqual([["4", "not verified"], ["3", "not verified"], ["1", "verified"], ["0", "verified"]]);
  });

  it("counts the lines that are not records, and says they are not shown", async () => {
    const broken: AuditLogView = {
      records: [record(0)],
      total: 1,
      matched: 1,
      truncated: false, full: false,
      verification: { ok: false, records: 1, verified: 0, unreadableLines: 3, broken: { line: 1, reason: "this line is not a valid record" }, newestRecordsChecked: false }
    };
    render(<AuditLogPanel client={new FakeAuditLogClient(broken)} />);
    await settle();
    expect(chain().textContent).toMatch(/0 records come before the break and are verified; the 1 record from there on is shown, and not vouched for/);
    expect(chain().textContent).toMatch(/3 lines are not records at all and are not shown/);
  });

  it("shows every record the command returned, even when a damaged log has two with one number, and never leaves a stale row", async () => {
    const dup = [record(2), record(1, { who: "first copy" }), record(1, { who: "second copy" }), record(0)];
    const client = new FakeAuditLogClient(view(4, { records: dup, verification: { ok: false, records: 4, verified: 2, unreadableLines: 0, broken: { line: 3, reason: "records are missing or reordered here" }, newestRecordsChecked: false } }));
    render(<AuditLogPanel client={client} />);
    await settle();
    expect(rows().map((row) => row.textContent?.includes("copy") ? (row as HTMLTableRowElement).cells[3].textContent : row.getAttribute("data-seq"))).toEqual(["2", "first copy", "second copy", "0"]);
    // a search that returns fewer leaves exactly those rows, not the old ones under them
    client.set("zzz", view(4, { records: [record(7), record(6), record(5)], matched: 3 }));
    typeAndSearch("zzz");
    await settle();
    expect(seqs()).toEqual(["7", "6", "5"]);
    expect(screen.getByLabelText("Summary").textContent).toBe('3 records match "zzz", out of 4, newest first.');
  });

  it("does not call a log of nothing but unreadable lines empty, or say nothing writes to it", async () => {
    const junk: AuditLogView = {
      records: [],
      total: 0,
      matched: 0,
      truncated: false, full: false,
      verification: { ok: false, records: 0, verified: 0, unreadableLines: 2, broken: { line: 1, reason: "this line is not a valid record" }, newestRecordsChecked: false }
    };
    render(<AuditLogPanel client={new FakeAuditLogClient(junk)} />);
    await settle();
    expect(screen.queryByText(/no audit records yet/i)).toBeNull();
    expect(screen.queryByText(/nothing in dream command writes/i)).toBeNull();
    expect(screen.getByText("No record in the log could be read.")).toBeTruthy();
    expect(chain().textContent).toContain("Chain broken at line 1:");
    expect(chain().textContent).toContain("no record that can be read comes after it.");
    expect(chain().textContent).not.toMatch(/the 0 records/);
  });

  it("says the chain cannot show a log written again with a new chain either", async () => {
    render(<AuditLogPanel client={new FakeAuditLogClient(view(2))} />);
    await settle();
    expect(chain().textContent).toMatch(/whether the whole log was written again with a new chain/);
  });

  it("says it in the singular when one line is not a record", async () => {
    const broken: AuditLogView = {
      records: [record(0)],
      total: 1,
      matched: 1,
      truncated: false, full: false,
      verification: { ok: false, records: 1, verified: 0, unreadableLines: 1, broken: { line: 2, reason: "this line is not a valid record" }, newestRecordsChecked: false }
    };
    render(<AuditLogPanel client={new FakeAuditLogClient(broken)} />);
    await settle();
    expect(chain().textContent).toContain(" 1 line is not a record at all and is not shown.");
    expect(chain().textContent).not.toMatch(/not records at all/);
  });

  it("lists the records as the command returned them, newest first, every field as stored", async () => {
    const records = [record(2, { who: "agent:main", decision: null, detail: null }), record(1, { what: "approval.decision", scope: "session" }), record(0)];
    render(<AuditLogPanel client={new FakeAuditLogClient(view(3, { records }))} />);
    await settle();
    expect(seqs()).toEqual(["2", "1", "0"]);
    const cells = (row: HTMLTableRowElement) => [...row.cells].map((c) => c.textContent);
    expect(cells(rows()[0] as HTMLTableRowElement)).toEqual(["2", "verified", "2026-11-19T12:02:00Z", "agent:main", "policy.change", "project:demo", "—", "—"]);
    expect(cells(rows()[1] as HTMLTableRowElement)).toEqual(["1", "verified", "2026-11-19T12:01:00Z", "owner", "approval.decision", "session", "deny", "detail 1"]);
    const headers = within(screen.getByRole("table", { name: /audit records/i })).getAllByRole("columnheader").map((h) => h.textContent);
    expect(headers).toEqual(["Record", "Chain", "Time", "Who", "What", "Scope", "Decision", "Detail"]);
    expect(screen.getByLabelText("Summary").textContent).toBe("3 records, newest first.");
  });

  it("shows what a record says as text, never as markup", async () => {
    const hostile = record(0, { who: "<img src=x onerror=alert(1)>", detail: "<script>window.hacked = 1</script> <b>bold</b>" });
    const { container } = render(<AuditLogPanel client={new FakeAuditLogClient(view(1, { records: [hostile] }))} />);
    await settle();
    expect(container.querySelector("img, script, b")).toBeNull();
    expect(rows()[0].textContent).toContain("<img src=x onerror=alert(1)>");
    expect(rows()[0].textContent).toContain("<b>bold</b>");
  });

  it("searches when the owner submits, with the text trimmed, and no search is null", async () => {
    const client = new FakeAuditLogClient(view(3));
    render(<AuditLogPanel client={client} />);
    await settle();
    typeAndSearch("  agent:main  ");
    await settle();
    expect(client.calls).toEqual([null, "agent:main"]);
    // typing alone makes no request
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "deny" } });
    await settle();
    expect(client.calls).toEqual([null, "agent:main"]);
    // a blank search is no search
    typeAndSearch("   ");
    await settle();
    expect(client.calls).toEqual([null, "agent:main", null]);
  });

  it("submits a search with the Enter key", async () => {
    const client = new FakeAuditLogClient(view(3));
    render(<AuditLogPanel client={client} />);
    await settle();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "deny" } });
    fireEvent.submit(screen.getByRole("search"));
    await settle();
    expect(client.calls).toEqual([null, "deny"]);
  });

  it("names the search in what it shows: how many match, out of how many, and when none do", async () => {
    const client = new FakeAuditLogClient(view(5));
    client.set("deny", view(5, { records: [record(4), record(2)], matched: 2 }));
    client.set("nothing like it", view(5, { records: [], matched: 0 }));
    render(<AuditLogPanel client={client} />);
    await settle();
    typeAndSearch("deny");
    await settle();
    expect(screen.getByLabelText("Summary").textContent).toBe('2 records match "deny", out of 5, newest first.');
    expect(seqs()).toEqual(["4", "2"]);
    typeAndSearch("nothing like it");
    await settle();
    expect(screen.getByText(/no record matches "nothing like it"/i).textContent).toMatch(/the log has 5 records/i);
    expect(screen.queryByRole("table")).toBeNull();
    // the chain is still reported for the whole log, whatever matched
    expect(chain().textContent).toContain("Chain verified:");
  });

  it("clears the search, and the button is there only while there is something to clear", async () => {
    const client = new FakeAuditLogClient(view(3));
    render(<AuditLogPanel client={client} />);
    await settle();
    expect(screen.queryByRole("button", { name: /^clear$/i })).toBeNull();
    typeAndSearch("deny");
    await settle();
    fireEvent.click(screen.getByRole("button", { name: /^clear$/i }));
    await settle();
    expect(client.calls).toEqual([null, "deny", null]);
    expect((screen.getByRole("searchbox") as HTMLInputElement).value).toBe("");
    expect(screen.queryByRole("button", { name: /^clear$/i })).toBeNull();
  });

  it("stops the search text at the length the command takes", async () => {
    render(<AuditLogPanel client={new FakeAuditLogClient(view(1))} />);
    await settle();
    expect(screen.getByRole("searchbox").getAttribute("maxlength")).toBe("200");
  });

  it("says when the list was cut, and how many there are", async () => {
    const cut = view(3, { total: 1203, matched: 1203, truncated: true });
    render(<AuditLogPanel client={new FakeAuditLogClient(cut)} />);
    await settle();
    expect(screen.getByLabelText("Summary").textContent).toBe("Showing the newest 3 of 1,203 records.");
    const client = new FakeAuditLogClient(cut);
    client.set("deny", view(3, { total: 1203, matched: 700, truncated: true }));
    cleanup();
    render(<AuditLogPanel client={client} />);
    await settle();
    typeAndSearch("deny");
    await settle();
    expect(screen.getByLabelText("Summary").textContent).toBe('Showing the newest 3 of 700 records that match "deny", out of 1,203.');
  });

  it("says why a read failed, shows no list, and does not call an unread log verified", async () => {
    render(<AuditLogPanel client={new FakeAuditLogClient(new Error("it is too large to read whole (70 MiB; the limit is 64 MiB), so it is not shown as verified"))} />);
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("Could not read the audit log: it is too large to read whole (70 MiB; the limit is 64 MiB), so it is not shown as verified");
    expect(screen.queryByRole("table")).toBeNull();
    expect(screen.queryByLabelText("Chain check")).toBeNull();
  });

  it("keeps the last view when a refresh fails, and says it is out of date", async () => {
    const client = new FakeAuditLogClient(view(2));
    render(<AuditLogPanel client={client} />);
    await settle();
    client.setFallback(new Error("disk went away"));
    fireEvent.click(screen.getByRole("button", { name: /^refresh$/i }));
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("Could not refresh: disk went away. What is shown below is out of date.");
    expect(seqs()).toEqual(["1", "0"]);
    // and a refresh that works takes the message away
    client.setFallback(view(3));
    fireEvent.click(screen.getByRole("button", { name: /^refresh$/i }));
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(seqs()).toEqual(["2", "1", "0"]);
  });

  it("does not vouch for a log it could not read: after a failed refresh the chain status says it is from an earlier read", async () => {
    const client = new FakeAuditLogClient(view(2));
    render(<AuditLogPanel client={client} />);
    await settle();
    expect(chain().className).toContain("al-chain-ok");
    client.setFallback(new Error("disk went away"));
    fireEvent.click(screen.getByRole("button", { name: /^refresh$/i }));
    await settle();
    expect(chain().textContent).toMatch(/^Out of date, from the last read that worked: Chain verified:/);
    expect(chain().className).not.toContain("al-chain-ok");
    // a read that works again takes it back
    client.setFallback(view(2));
    fireEvent.click(screen.getByRole("button", { name: /^refresh$/i }));
    await settle();
    expect(chain().textContent).toMatch(/^Chain verified:/);
    expect(chain().className).toContain("al-chain-ok");
  });

  it("says a broken chain is broken even when it is from an earlier read, and that it is out of date", async () => {
    const broken: AuditLogView = {
      records: [record(1, { verified: false }), record(0)],
      total: 2,
      matched: 2,
      truncated: false, full: false,
      verification: { ok: false, records: 2, verified: 1, unreadableLines: 0, broken: { line: 2, reason: "this record was changed: what it says does not match its hash" }, newestRecordsChecked: false }
    };
    const client = new FakeAuditLogClient(broken);
    render(<AuditLogPanel client={client} />);
    await settle();
    client.setFallback(new Error("disk went away"));
    fireEvent.click(screen.getByRole("button", { name: /^refresh$/i }));
    await settle();
    expect(chain().textContent).toMatch(/^Out of date, from the last read that worked: Chain broken at line 2:/);
    expect(chain().getAttribute("role")).toBe("alert");
  });

  it("refreshes with the search that was made, not the one being typed", async () => {
    const client = new FakeAuditLogClient(view(3));
    render(<AuditLogPanel client={client} />);
    await settle();
    typeAndSearch("deny");
    await settle();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "something else, not yet submitted" } });
    fireEvent.click(screen.getByRole("button", { name: /^refresh$/i }));
    await settle();
    expect(client.calls).toEqual([null, "deny", "deny"]);
  });

  it("does not let a slow answer replace a newer one", async () => {
    const client = new FakeAuditLogClient(view(1));
    client.set("late", view(1, { records: [record(7, { who: "the slow one" })], matched: 1, total: 9 }));
    client.set("early", view(1, { records: [record(8, { who: "the quick one" })], matched: 1, total: 9 }));
    render(<AuditLogPanel client={client} />);
    await settle();
    const releaseLate = client.holdNext();
    typeAndSearch("late");
    typeAndSearch("early");
    await settle();
    expect(seqs()).toEqual(["8"]);
    releaseLate();
    await settle();
    expect(seqs()).toEqual(["8"]);
    expect(rows()[0].textContent).toContain("the quick one");
  });

  it("disables Refresh while it is reading", async () => {
    const client = new FakeAuditLogClient(view(1));
    const release = client.holdNext();
    render(<AuditLogPanel client={client} />);
    expect((screen.getByRole("button", { name: /^refresh$/i }) as HTMLButtonElement).disabled).toBe(true);
    release();
    await settle();
    expect((screen.getByRole("button", { name: /^refresh$/i }) as HTMLButtonElement).disabled).toBe(false);
  });
});

// ---- the owner's repair (ADR 0019) ----------------------------------------------------------------------------------

const brokenView = (): AuditLogView => ({
  records: [record(1, { verified: false }), record(0)],
  total: 2,
  matched: 2,
  truncated: false, full: false,
  verification: { ok: false, records: 2, verified: 1, unreadableLines: 0, broken: { line: 2, reason: "this record was changed: what it says does not match its hash" }, newestRecordsChecked: false }
});
const repairedBroken: RepairResult = {
  kind: "brokenChain",
  keptFile: "audit.broken-0123456789abcdef.jsonl",
  keptBytes: 812,
  keptSha256: "f".repeat(64),
  record: { seq: 0, at: "2026-12-04T13:00:00Z", who: "owner", what: "audit log repaired", scope: "audit log", decision: null, detail: "the log did not verify at line 2", prev: "0".repeat(64), hash: "b".repeat(64) }
};
const repairedUnfinished: RepairResult = { ...repairedBroken, kind: "unfinishedLine", keptFile: "audit.unfinished-fedcba9876543210.part", keptBytes: 1, keptSha256: "e".repeat(64) };
const repairGroup = () => screen.queryByRole("group", { name: /repair the audit log/i });
const startRepair = () => fireEvent.click(screen.getByRole("button", { name: /repair the log/i }));

describe("AuditLogPanel repair", () => {
  it("offers the repair only for a log that does not verify, and says what it does and that it deletes nothing", async () => {
    render(<AuditLogPanel client={new FakeAuditLogClient(view(2))} />);
    await settle();
    expect(repairGroup()).toBeNull();
    cleanup();
    const client = new FakeAuditLogClient(brokenView());
    render(<AuditLogPanel client={client} />);
    await settle();
    const group = repairGroup();
    expect(group).not.toBeNull();
    expect(group!.textContent).toMatch(/an approval gate refuses any request it cannot record/i);
    // it does not say that agents are paused: this page knows of no gate or session, and says only what holds of a gate
    expect(group!.textContent).not.toMatch(/agents are paused/i);
    expect(group!.textContent).toMatch(/deletes nothing/i);
    expect(group!.textContent).toMatch(/unfinished last line is set aside whole in a file beside the log/i);
    expect(group!.textContent).toMatch(/keeps the whole log in a file beside the new one/i);
    expect(client.repairCalls).toBe(0);
  });

  it("asks for a confirmation first, and cancelling does nothing", async () => {
    const client = new FakeAuditLogClient(brokenView());
    render(<AuditLogPanel client={client} />);
    await settle();
    startRepair();
    expect(screen.getByRole("alertdialog", { name: /confirm the repair/i }).textContent).toMatch(/the break stays on record/i);
    expect(client.repairCalls).toBe(0);
    fireEvent.click(screen.getByRole("button", { name: /cancel/i }));
    await settle();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(client.repairCalls).toBe(0);
    expect(screen.getByRole("button", { name: /repair the log/i })).toBeTruthy();
  });

  it("repairs once when confirmed, says what was kept and where, and reads the log again", async () => {
    const client = new FakeAuditLogClient(brokenView());
    client.setRepair(repairedBroken, view(1));
    render(<AuditLogPanel client={client} />);
    await settle();
    startRepair();
    fireEvent.click(screen.getByRole("button", { name: /repair now/i }));
    await settle();
    expect(client.repairCalls).toBe(1);
    expect(client.calls).toEqual([null, null]);
    const said = screen.getByLabelText("Repair result").textContent!;
    expect(said).toContain("audit.broken-0123456789abcdef.jsonl");
    expect(said).toContain("812 bytes");
    expect(said).toContain("f".repeat(64));
    expect(said).toMatch(/a new log was started/i);
    // the log verifies now, so the repair is no longer offered, and what was done stays on the page
    expect(chain().textContent).toContain("Chain verified:");
    expect(repairGroup()).toBeNull();
    expect(screen.getByLabelText("Repair result")).toBeTruthy();
  });

  it("says what an unfinished line's repair set aside, in the singular too", async () => {
    const client = new FakeAuditLogClient(brokenView());
    client.setRepair(repairedUnfinished, view(1));
    render(<AuditLogPanel client={client} />);
    await settle();
    startRepair();
    fireEvent.click(screen.getByRole("button", { name: /repair now/i }));
    await settle();
    expect(screen.getByLabelText("Repair result").textContent).toMatch(/an unfinished last line of 1 byte was set aside whole in audit\.unfinished-fedcba9876543210\.part/);
  });

  it("says why a repair did not happen, keeps the break in view and lets the owner try again", async () => {
    const client = new FakeAuditLogClient(brokenView());
    client.setRepair(new Error("a file named audit.broken-0123456789abcdef.jsonl is already there with other content, so nothing was changed"));
    render(<AuditLogPanel client={client} />);
    await settle();
    startRepair();
    fireEvent.click(screen.getByRole("button", { name: /repair now/i }));
    await settle();
    const alert = screen.getAllByRole("alert").find((el) => /the repair did not happen/i.test(el.textContent ?? ""))!;
    expect(alert.textContent).toMatch(/already there with other content/);
    expect(alert.textContent).toMatch(/the log is as it was/i);
    expect(chain().getAttribute("role")).toBe("alert");
    expect(screen.queryByLabelText("Repair result")).toBeNull();
    expect(screen.getByRole("button", { name: /repair the log/i })).toBeTruthy();
  });

  it("cannot be asked twice while it is working", async () => {
    const client = new FakeAuditLogClient(brokenView());
    client.setRepair(repairedBroken, view(1));
    const release = client.holdNextRepair();
    render(<AuditLogPanel client={client} />);
    await settle();
    startRepair();
    fireEvent.click(screen.getByRole("button", { name: /repair now/i }));
    await settle();
    expect(screen.getByRole("button", { name: /repairing/i }).hasAttribute("disabled")).toBe(true);
    expect(screen.getByRole("button", { name: /cancel/i }).hasAttribute("disabled")).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: /repairing/i }));
    release();
    await settle();
    expect(client.repairCalls).toBe(1);
  });

  it("does not offer the repair for a log it could not read this time: what it knows is out of date", async () => {
    const client = new FakeAuditLogClient(brokenView());
    render(<AuditLogPanel client={client} />);
    await settle();
    expect(repairGroup()).not.toBeNull();
    client.setFallback(new Error("the audit log could not be read"));
    fireEvent.click(screen.getByRole("button", { name: /refresh/i }));
    await settle();
    expect(repairGroup()).toBeNull();
  });
});

describe("AuditLogPanel, a log that is nearly full", () => {
  const fullView = (): AuditLogView => view(2, { full: true });
  const startedNew: RepairResult = { kind: "fullLog", keptFile: "audit.full-0123456789abcdef.jsonl", keptBytes: 67000000, keptSha256: "c".repeat(64), record: { seq: 0, at: "2026-12-04T13:00:00Z", who: "owner", what: "audit log repaired", scope: "audit log", decision: null, detail: "the log verified and was full", prev: "0".repeat(64), hash: "b".repeat(64) } };

  it("offers to start a new log when the log verifies but has under 1 MiB of room, and says nothing is deleted", async () => {
    const client = new FakeAuditLogClient(fullView());
    render(<AuditLogPanel client={client} />);
    await settle();
    expect(chain().textContent).toContain("Chain verified:");
    const group = repairGroup();
    expect(group).not.toBeNull();
    expect(group!.textContent).toMatch(/nearly full/i);
    expect(group!.textContent).toMatch(/less than 1 MiB of room left of the 64 MiB/);
    expect(group!.textContent).toMatch(/deletes nothing/i);
    expect(screen.getByRole("button", { name: /start a new log/i })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /repair the log/i })).toBeNull();
  });

  it("does not offer it for a log with room, and a log that does not verify gets the repair's words whether or not it is full", async () => {
    render(<AuditLogPanel client={new FakeAuditLogClient(view(2))} />);
    await settle();
    expect(repairGroup()).toBeNull();
    cleanup();
    render(<AuditLogPanel client={new FakeAuditLogClient({ ...brokenView(), full: true })} />);
    await settle();
    expect(repairGroup()!.textContent).toMatch(/does not verify/i);
    expect(screen.getByRole("button", { name: /repair the log/i })).toBeTruthy();
  });

  it("asks for a confirmation, starts the new log once, says where the old one was kept and reads again", async () => {
    const client = new FakeAuditLogClient(fullView());
    client.setRepair(startedNew, view(1));
    render(<AuditLogPanel client={client} />);
    await settle();
    fireEvent.click(screen.getByRole("button", { name: /start a new log/i }));
    expect(screen.getByRole("alertdialog", { name: /confirm the repair/i }).textContent).toMatch(/this one is kept whole/i);
    expect(client.repairCalls).toBe(0);
    fireEvent.click(screen.getByRole("button", { name: /start it now/i }));
    await settle();
    expect(client.repairCalls).toBe(1);
    const said = screen.getByLabelText("Repair result").textContent!;
    expect(said).toMatch(/started a new log/i);
    expect(said).toContain("audit.full-0123456789abcdef.jsonl");
    expect(said).toContain("c".repeat(64));
    expect(repairGroup()).toBeNull();
  });
});
