import { join } from "node:path";
import { applyOutsideEdit, createProjectBasic } from "../lib/fixture.ts";
import { button, click, pageText, setInput, tab, type RawCall, dismissFirstRun, openPanel } from "../lib/page.ts";
import { until } from "../lib/wait.ts";
import { EVERYTHING, type Scenario } from "./types.ts";

const PANEL = ".workspace-panel";
const answered = (calls: RawCall[], command: string) => calls.some((c) => c.command === command && c.ok === true);

/** The Changes tab on a clean repository, then on one a file was edited in from outside, then the diff of that file. */
export const changes: Scenario = {
  id: "changes",
  summary: "Open a project, show its git changes (none), edit files from outside the app, watch the list update, and open a diff.",
  async run(ctx) {
    const { cdp } = ctx;
    const project = createProjectBasic(join(ctx.workDir, "changes-project"));
    await ctx.freshPage();
    await dismissFirstRun(cdp);

    await openPanel(cdp, "Files");
    await until("the workspace panel", () => cdp.evaluate<boolean>(`!!document.querySelector(".workspace-panel")`));
    await setInput(cdp, 'input[aria-label="Folder"]', project.root);
    await click(cdp, button("Open"));
    await until("the tree", () => cdp.evaluate<boolean>(`document.querySelectorAll('[role=treeitem]').length >= 3`));

    await click(cdp, tab("Changes"));
    await until("the changes panel", () => cdp.evaluate<boolean>(`!!document.querySelector(".git-panel") && !document.querySelector(".git-panel").innerText.includes("Loading changes")`));
    const clean = await pageText(cdp, ".git-panel");
    ctx.check("a clean repository says there are no changes", clean.includes("No changes"), clean.slice(0, 200));
    ctx.check("the branch is main", clean.includes("main"), clean.slice(0, 200));
    const opened = await ctx.peekCalls();
    ctx.check("the page asked for the status with git_status and was answered", answered(opened, "git_status"), JSON.stringify(opened.map((c) => c.command)));
    ctx.check("the page started a watcher with git_watch", answered(opened, "git_watch"), JSON.stringify(opened.map((c) => c.command)));
    await ctx.capture("clean", EVERYTHING, PANEL);

    const edit = applyOutsideEdit(project.root);
    // no button is pressed: the watcher is what updates the list
    await until("the list to show both files", async () => {
      const text = await pageText(cdp, ".git-panel");
      return text.includes("README.md") && text.includes("notes.txt");
    }, { timeoutMs: 30_000 });
    const listed = await pageText(cdp, ".git-panel");
    ctx.check("the list shows the modified file and the new file without anything being pressed", listed.includes(edit.modified[0]!) && listed.includes(edit.untracked[0]!), listed.slice(0, 300));
    await ctx.capture("dirty", EVERYTHING, PANEL);

    await click(cdp, `[...document.querySelectorAll("button.git-file")].find((b) => b.textContent.includes("README.md"))`);
    await until("the diff", async () => (await pageText(cdp, ".git-panel")).includes("Edited from outside the app."), { timeoutMs: 30_000 });
    ctx.check("the diff shows the added line", (await pageText(cdp, ".git-panel")).includes("Edited from outside the app."));
    ctx.check("the page asked for the diff with git_diff and was answered", answered(await ctx.peekCalls(), "git_diff"));
    await ctx.capture("diff", EVERYTHING, PANEL);

    ctx.captureDataDir("end");
    ctx.captureMemory("end");
  }
};
