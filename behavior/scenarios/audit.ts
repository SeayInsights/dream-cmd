import { auditLines, writeAuditLog } from "../lib/fixture.ts";
import { button, click, pageText, dismissFirstRun, openPanel } from "../lib/page.ts";
import { sleep, until } from "../lib/wait.ts";
import { EVERYTHING, type Scenario } from "./types.ts";

const PANEL = ".audit-panel";
// the Files panel stays built behind this one and has a Refresh of its own, so the button is looked for inside the Audit panel
const refreshButton = `[...document.querySelectorAll(".audit-panel button")].find((b) => b.textContent.trim() === "Refresh")`;

const chain = (ctx: { cdp: { evaluate<T>(e: string): Promise<T> } }) =>
  ctx.cdp.evaluate<string>(`document.querySelector('.audit-panel [aria-label="Chain check"]')?.textContent ?? ""`);
const chainRole = (ctx: { cdp: { evaluate<T>(e: string): Promise<T> } }) =>
  ctx.cdp.evaluate<string>(`document.querySelector('.audit-panel [aria-label="Chain check"]')?.getAttribute("role") ?? ""`);

/** The Audit page on no log, a whole log of twelve records, and the same log with a middle record deleted. */
export const audit: Scenario = {
  id: "audit",
  summary: "Open the Audit page with no log, write a whole chain of 12 records, then delete one from the middle and see the break.",
  async run(ctx) {
    const { cdp } = ctx;
    await ctx.freshPage();
    await dismissFirstRun(cdp);
    const refresh = async () => {
      await until("Refresh enabled", () => cdp.evaluate<boolean>(`!(${refreshButton}).disabled`));
      await click(cdp, refreshButton);
      await until("the read to finish", () => cdp.evaluate<boolean>(`!document.querySelector('.audit-panel [aria-label="Reading"]') && !(${refreshButton}).disabled`));
      await sleep(150);
    };

    if (!(await cdp.evaluate<boolean>(`!!(${button("Audit log")})`))) await click(cdp, button("More tools"));
    await openPanel(cdp, "Audit log");
    await until("the audit panel", () => cdp.evaluate<boolean>(`!!document.querySelector(".audit-panel") && !document.querySelector('.audit-panel [aria-label="Reading"]')`));
    const empty = await pageText(cdp, ".audit-panel");
    ctx.check("with no log the page says there are no records", empty.includes("No audit records yet"), empty.slice(0, 300));
    ctx.check("with no log the page does not say the chain is verified", !(await chain(ctx)).includes("verified"), await chain(ctx));
    ctx.check("the page read the log with audit_log_read and was answered", (await ctx.peekCalls()).some((c) => c.command === "audit_log_read" && c.ok === true));
    await ctx.capture("no-log", EVERYTHING, PANEL);

    const whole = auditLines(12);
    writeAuditLog(ctx.appDataDir, whole);
    await refresh();
    const verified = await chain(ctx);
    ctx.check("a whole log of 12 records is verified, and says all 12 are in order", verified.startsWith("Chain verified: all 12 records are in order"), verified.slice(0, 200));
    ctx.check("the verdict is a status and not an alert", (await chainRole(ctx)) === "status", await chainRole(ctx));
    const rows = await cdp.evaluate<number>(`document.querySelectorAll('.audit-panel .al-table tbody tr').length`);
    ctx.check("all 12 records are listed", rows === 12, String(rows));
    const summary = await cdp.evaluate<string>(`document.querySelector('.audit-panel [aria-label="Summary"]')?.textContent ?? ""`);
    ctx.check("the summary says 12 records, newest first", summary === "12 records, newest first.", summary);
    await ctx.capture("whole", EVERYTHING, PANEL);

    writeAuditLog(ctx.appDataDir, whole.filter((_, i) => i !== 4));
    await refresh();
    const broken = await chain(ctx);
    ctx.check("a record deleted from the middle breaks the chain at the line after it", broken.startsWith("Chain broken at line 5"), broken.slice(0, 200));
    ctx.check("the break is an alert", (await chainRole(ctx)) === "alert", await chainRole(ctx));
    ctx.check("the page does not say 'Chain verified' anywhere once it is broken", !(await pageText(cdp, ".audit-panel")).includes("Chain verified"));
    await ctx.capture("broken", EVERYTHING, PANEL);

    ctx.captureDataDir("end");
    ctx.captureMemory("end");
  }
};
