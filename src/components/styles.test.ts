import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

// Read from disk: Vitest turns an imported stylesheet into nothing, even with `?raw`.
const read = (relative: string) => readFileSync(new URL(relative, import.meta.url), "utf8");
const treeCss = read("./FileTree/FileTree.css");
const editorCss = read("./Editor/Editor.css");

// What the files panel's stylesheets promise that a screenshot showed was missing (work order 2f71a929). jsdom does no
// layout, so these read the rules themselves: they hold a rule to its declaration, and the real window is where it is
// seen to work.

/** The declarations of the first rule whose selector list contains `selector` exactly. */
function rule(css: string, selector: string): string {
  // comments out first: one above a rule would otherwise be read as part of its selector
  const blocks = [...css.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{}]+)\{([^{}]*)\}/g)];
  const found = blocks.find(([, selectors]) =>
    selectors
      .split(",")
      .map((s) => s.trim())
      .includes(selector)
  );
  expect(found, `a rule for ${selector}`).toBeTruthy();
  return (found as RegExpMatchArray)[2];
}

describe("the files panel's stylesheets", () => {
  it("mark the selected row with an accent edge as well as its fill, so it is not told by colour alone", () => {
    expect(rule(treeCss, ".ft-selected")).toMatch(/box-shadow:\s*inset\s+2px\s+0\s+0\s+#95f5d0/);
  });

  it("keep a row's icon at its size when the name beside it is long", () => {
    // a flex row shrinks what it can: without this a long name crushes the icon to a dot (seen in the real window)
    expect(rule(treeCss, ".ft-row svg")).toMatch(/flex:\s*none/);
  });

  it("keep the selected row's edge when it is hovered", () => {
    expect(rule(treeCss, ".ft-row.ft-selected:hover")).toMatch(/box-shadow:\s*inset\s+2px\s+0\s+0\s+#95f5d0/);
  });

  it("draw the tab strip's scrollbar only while the strip is hovered or has focus inside it", () => {
    // at rest the thumb is transparent: nothing is drawn beside the tabs
    expect(rule(editorCss, ".ed-tabs")).toMatch(/scrollbar-color:\s*transparent\s+transparent/);
    // and it appears when the strip is hovered or something inside it has focus
    const shown = rule(editorCss, ".ed-tabs:hover");
    expect(shown).toMatch(/scrollbar-color:\s*#2b3034\s+transparent/);
    expect(rule(editorCss, ".ed-tabs:focus-within")).toMatch(/scrollbar-color:\s*#2b3034\s+transparent/);
  });
});
