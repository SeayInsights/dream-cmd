import { readFileSync } from "node:fs";
import { join } from "node:path";
import { createProjectBasic } from "../lib/fixture.ts";
import { button, click, pageText, setInput, treeItem, type RawCall, dismissFirstRun, openPanel } from "../lib/page.ts";
import { until } from "../lib/wait.ts";
import { EVERYTHING, type Scenario } from "./types.ts";

const EDIT = "// edited by the behavior harness\n";
const PANEL = ".workspace-panel";

const answered = (calls: RawCall[], command: string, mention?: string) =>
  calls.some((c) => c.command === command && c.ok === true && (mention === undefined || JSON.stringify(c.args ?? null).includes(mention)));

/** Shell, then Files: open a folder, expand a subfolder, open a file, change it, save it, and check the disk. */
export const files: Scenario = {
  id: "files",
  summary: "Open a project folder, browse its tree, open a file, edit and save it, and confirm the file on disk changed.",
  async run(ctx) {
    const { cdp } = ctx;
    const project = createProjectBasic(join(ctx.workDir, "files-project"));
    await ctx.freshPage();
    await dismissFirstRun(cdp);

    const names = await cdp.evaluate<string[]>(`[...document.querySelectorAll(".top-bar button")].map((b) => b.getAttribute("aria-label") || b.textContent.trim())`);
    const wanted = ["Files", "Sessions", "Tasks", "Agents", "Connections", "Approval gate", "More tools"];
    ctx.check("the top bar offers Files, Sessions, Tasks, Agents, Connections, the Approval gate and More tools, by name", wanted.every((n) => names.includes(n)), JSON.stringify(names));
    await ctx.capture("shell", EVERYTHING, ".top-bar");

    await openPanel(cdp, "Files");
    await until("the workspace panel", () => cdp.evaluate<boolean>(`!!document.querySelector(".workspace-panel")`));
    await setInput(cdp, 'input[aria-label="Folder"]', project.root);
    await click(cdp, button("Open"));
    await until("the project's three entries", () => cdp.evaluate<boolean>(`document.querySelectorAll('[role=treeitem]').length >= 3`));
    const top = await cdp.evaluate<string[]>(`[...document.querySelectorAll('[role=treeitem]')].map((e) => e.getAttribute("data-name"))`);
    ctx.check("the tree lists README.md, package.json and src", ["README.md", "package.json", "src"].every((n) => top.includes(n)) && top.length === 3, JSON.stringify(top));
    ctx.check("the page asked for the folder with fs_list and was answered", answered(await ctx.peekCalls(), "fs_list"), JSON.stringify((await ctx.peekCalls()).map((c) => c.command)));

    await click(cdp, treeItem("src"));
    await until("src expanded", () => cdp.evaluate<boolean>(`!!(${treeItem("App.tsx")}) && !!(${treeItem("util.ts")})`));
    await ctx.capture("tree", EVERYTHING, PANEL);

    await click(cdp, treeItem("App.tsx"));
    await until("the editor tab", () => cdp.evaluate<boolean>(`document.querySelectorAll('.ed-tabs [role=tab]').length === 1`));
    await until("the file's text in the editor", () => cdp.evaluate<boolean>(`document.querySelector(".cm-content")?.innerText.includes("Hello from the fixture")`));
    const shown = await cdp.evaluate<string>(`document.querySelector(".cm-content").innerText`);
    const original = readFileSync(join(project.root, "src", "App.tsx"), "utf8");
    ctx.check("the editor shows the file as it is on disk", shown.replace(/\s+/g, " ").trim() === original.replace(/\s+/g, " ").trim(), shown);
    ctx.check("the page read the file with fs_read and was answered", answered(await ctx.peekCalls(), "fs_read", "App.tsx"));
    await ctx.capture("opened", EVERYTHING, PANEL);

    await cdp.evaluate(`document.querySelector(".cm-content").focus(), true`);
    await cdp.send("Input.insertText", { text: EDIT });
    await until("the unsaved mark", () => cdp.evaluate<boolean>(`!!document.querySelector('.ed-dot[aria-label="Unsaved changes"]')`));
    await ctx.capture("edited", EVERYTHING, PANEL);

    await until("the Save button enabled", () => cdp.evaluate<boolean>(`!(${button("Save")}).disabled`));
    await click(cdp, button("Save"));
    await until("the unsaved mark gone", () => cdp.evaluate<boolean>(`!document.querySelector('.ed-dot[aria-label="Unsaved changes"]')`));
    const onDisk = readFileSync(join(project.root, "src", "App.tsx"), "utf8");
    ctx.check("the file on disk now has the edit and everything it had before", onDisk === EDIT + original, JSON.stringify(onDisk.slice(0, 80)));
    ctx.check("the page wrote it with fs_write and was answered", answered(await ctx.peekCalls(), "fs_write", "App.tsx"));
    ctx.check("the panel no longer says there are unsaved changes", !(await pageText(cdp, PANEL)).includes("Unsaved changes"));
    await ctx.capture("saved", EVERYTHING, PANEL);

    ctx.captureDataDir("end");
    ctx.captureMemory("end");
  }
};
