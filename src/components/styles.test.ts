import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

// Read from disk: Vitest turns an imported stylesheet into nothing, even with `?raw`.
const read = (relative: string) => readFileSync(new URL(relative, import.meta.url), "utf8");
const treeCss = read("./FileTree/FileTree.css");
const editorCss = read("./Editor/Editor.css");
const tasksCss = read("./TasksPanel/TasksPanel.css");
// The shell's own stylesheet has media queries for narrow windows; only what comes before the first is read here.
const shellFull = read("../styles.css");
const shellCss = shellFull.slice(0, shellFull.indexOf("@media"));
const tokensCss = read("../tokens.css");

function cssFiles(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    if (entry.isDirectory() && (entry.name === "dist" || entry.name === "node_modules")) return [];
    const path = join(directory, entry.name);
    return entry.isDirectory() ? cssFiles(path) : entry.name.endsWith(".css") ? [path] : [];
  });
}

describe("the semantic theme", () => {
  it("defines dark and light roles and keeps literal colors in the token source", () => {
    expect(tokensCss).toContain(':root[data-theme="light"]');
    for (const role of ["canvas", "surface", "foreground", "accent", "success", "warning", "danger", "focus", "selection"]) {
      expect(tokensCss).toContain(`--ui-${role}:`);
    }
    const declared = new Set([...tokensCss.matchAll(/(--ui-[a-z0-9-]+):/g)].map((match) => match[1]));
    for (const path of cssFiles(fileURLToPath(new URL("../", import.meta.url)))) {
      if (path.endsWith("tokens.css")) continue;
      const css = readFileSync(path, "utf8");
      expect(css, path).not.toMatch(/#[\da-f]{3,8}\b|rgba?\(/i);
      for (const [, token] of css.matchAll(/var\((--ui-[a-z0-9-]+)\)/g)) {
        expect(declared.has(token), `${path} uses undefined ${token}`).toBe(true);
      }
    }
    for (const path of ["./Editor/editorTheme.ts", "./Terminal/Terminal.tsx"]) {
      expect(read(path), path).not.toMatch(/#[\da-f]{3,8}\b|rgba?\(/i);
    }
  });
});

/** The text inside the braces of the media query that starts with `header`, found by matching braces. */
function mediaBody(css: string, header: string): string {
  const start = css.indexOf(header);
  if (start < 0) throw new Error(`no media query ${header}`);
  let depth = 0;
  for (let i = css.indexOf("{", start); i < css.length; i++) {
    if (css[i] === "{") depth++;
    if (css[i] === "}" && --depth === 0) return css.slice(css.indexOf("{", start) + 1, i);
  }
  throw new Error(`unterminated media query ${header}`);
}

// What the files panel's stylesheets promise that a screenshot showed was missing (work order 2f71a929). jsdom does no
// layout and applies no cascade, so these read the rules themselves. A rule's text can pass while a later rule undoes
// it, so each promise is held two ways: the declaration is exact, and every rule that sets that property is listed, so
// a new rule that sets it (to cancel it on hover, say) is a failure until it is looked at. The real window is where
// the result is seen. What this cannot see: a later rule that removes the effect through a different property
// (`scrollbar-width: none`, `flex-shrink: 1`, `all: initial`) or a different selector for the same element.

interface Block {
  selectors: string[];
  body: string;
}

/** The rules of a stylesheet, comments out. Nested blocks are refused below, so there are no at-rules to confuse this. */
function blocks(css: string): Block[] {
  return [...css.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(([, selectors, body]) => ({
    selectors: selectors.split(",").map((s) => s.trim()),
    body
  }));
}

/** The value a rule gives a property, exactly as written (no trailing semicolon), or null if it does not set it. */
function value(block: Block, property: string): string | null {
  const found = block.body.match(new RegExp(`(?:^|[;\\s])${property}\\s*:\\s*([^;]*?)\\s*(?:;|$)`));
  return found ? found[1] : null;
}

/** Every rule that sets `property`, as [selectors, value], in the order they are written. */
function setting(css: string, property: string): Array<[string[], string]> {
  return blocks(css).flatMap((block) => {
    const v = value(block, property);
    return v === null ? [] : [[block.selectors, v] as [string[], string]];
  });
}

describe("the shell's stylesheet, for a window of normal width", () => {
  // jsdom does no layout, so these read the rules. Seen in the real window (work order 1edabe29): with only a minimum
  // height the page grew to 5203px under a body that cannot scroll, so the sidebar sat below the window and a panel
  // was as tall as the page. What this cannot see is a later rule, or a rule for a narrower window, undoing these.
  it("makes the shell exactly as tall as the window, not at least as tall", () => {
    const on = (property: string) => setting(shellCss, property).filter(([selectors]) => selectors.includes(".app-shell"));
    expect(on("height")).toEqual([[[".app-shell"], "100vh"]]);
    expect(on("min-height")).toEqual([]);
  });

  it("gives a shell with no project and a top bar two rows, the bar and the notice, since it has no command bar", () => {
    const rows = setting(shellCss, "grid-template-rows").filter(([selectors]) => selectors.some((s) => s.includes("no-project")));
    expect(rows).toEqual([[[".app-shell.no-project.has-top-bar"], "auto minmax(0, 1fr)"]]);
  });

  it("draws the scrollbars of the three scrolling columns in the panel's border colour, thin, not the bright default", () => {
    // the columns scroll now that the shell is the window's height; one rule sets it for all three
    expect(setting(shellCss, "scrollbar-color")).toEqual([[[".left-rail .rooms", ".command-surface", ".right-rail"], "var(--ui-border) transparent"]]);
    expect(setting(shellCss, "scrollbar-width")).toEqual([[[".left-rail .rooms", ".command-surface", ".right-rail"], "thin"]]);
  });

  it("lets the room list take what the sidebar and modes leave, and scroll inside it, so the sidebar is always in view", () => {
    const rooms = (property: string) => setting(shellCss, property).filter(([selectors]) => selectors.includes(".left-rail .rooms"));
    expect(rooms("flex")).toEqual([[[".left-rail .rooms"], "1 1 0"]]);
    expect(rooms("overflow-y")).toEqual([[[".left-rail .rooms"], "auto"]]);
    expect(setting(shellCss, "overflow").filter(([selectors]) => selectors.includes(".left-rail"))).toEqual([[[".left-rail"], "hidden"]]);
  });
});

describe("the shell's stylesheet, for medium and narrow windows", () => {
  // The rules that keep the no-project screen and the open panel usable below 1181px. They were found wrong by review
  // and measured in a browser (shell/layout-sweep-2.txt, run by hand, not by this suite). A test here cannot lay
  // anything out: it holds each declaration as written, under its exact selector, and fails when that one is removed or
  // changed. It does not see a later rule, a different selector, or the same selector with its classes in another
  // order undoing them, and it does not see rules it does not name. Reverting most of these breaks the layout in the
  // browser, but not all: a few repeat another rule's value and are pinned only so that removing them is noticed
  // (the narrow no-project rows repeat the base rule's; the narrow no-project height; the flex: none on the bars; the
  // 821 to 1180px no-project rows with a panel open, which repeat the rows the 1180px block already gives).
  const medium = mediaBody(shellFull, "@media (max-width: 1180px)");
  const middle = mediaBody(shellFull, "@media (min-width: 821px) and (max-width: 1180px)");
  const narrow = mediaBody(shellFull, "@media (max-width: 820px)");
  const only = (css: string, property: string, selector: string) =>
    setting(css, property).filter(([selectors]) => selectors.includes(selector)).map(([, value]) => value);

  it("keeps the no-project shell to two rows in a window of up to 1180px, so the top bar is not stretched", () => {
    expect(only(medium, "grid-template-rows", ".app-shell.no-project.has-top-bar")).toEqual(["auto minmax(0, 1fr)"]);
    expect(only(medium, "height", ".app-shell.no-project.has-top-bar")).toEqual(["100vh"]);
  });

  it("takes the rail and the centre out of the way when a panel is open: between 821 and 1180px the centre, below 821px the rail too", () => {
    expect(only(middle, "display", ".app-shell.has-panel .command-surface")).toEqual(["none"]);
    expect(only(middle, "display", ".app-shell.has-panel .empty-centre")).toEqual(["none"]);
    expect(only(middle, "grid-template-rows", ".app-shell.no-project.has-top-bar.has-panel")).toEqual(["auto minmax(0, 1fr)"]);
    for (const hidden of [".app-shell.has-panel .left-rail", ".app-shell.has-panel .command-surface", ".app-shell.has-panel .empty-centre"]) {
      expect(only(narrow, "display", hidden)).toEqual(["none"]);
    }
  });

  it("keeps the no-project shell a two-row grid as tall as the window below 821px, where the shell is otherwise a block", () => {
    expect(only(narrow, "display", ".app-shell.no-project.has-top-bar")).toEqual(["grid"]);
    expect(only(narrow, "grid-template-rows", ".app-shell.no-project.has-top-bar")).toEqual(["auto minmax(0, 1fr)"]);
    expect(only(narrow, "height", ".app-shell.no-project.has-top-bar")).toEqual(["100vh"]);
  });

  it("makes the open shell a column the height of the window below 821px, with the panel taking what the two bars leave", () => {
    expect(only(narrow, "display", ".app-shell.has-panel")).toEqual(["flex"]);
    expect(only(narrow, "flex-direction", ".app-shell.has-panel")).toEqual(["column"]);
    expect(only(narrow, "height", ".app-shell.has-panel")).toEqual(["100vh"]);
    expect(only(narrow, "flex", ".app-shell.has-panel .panel-slot")).toEqual(["1 1 0"]);
    expect(only(narrow, "flex", ".app-shell.has-panel .top-bar")).toEqual(["none"]);
    // a fixed allowance for the bars was wrong: the command bar wraps taller as the window narrows
    expect(shellFull).not.toContain("calc(100vh");
  });
});

describe("the task list's stylesheet", () => {
  // Seen in the real window (work order 1308938f): most rows are ready (171 of 194 in one project), so a bright "Ready" on
  // each made the usual state loudest and buried the rows that wait on something. The usual state is quiet; the rows that
  // wait are the ones in a colour. The real window is where the result is seen; this holds the rules.
  it("has no at-rules that could move a rule out of effect, which this reading could not see", () => {
    expect(tasksCss).not.toMatch(/@media|@supports|@layer|@container|@import/);
  });

  it("writes the ready line's rule after the base line's: both are one class, so the later one wins and a move would undo the quiet", () => {
    const order = blocks(tasksCss).flatMap((b) => b.selectors);
    expect(order.indexOf(".tp-ready")).toBeGreaterThan(order.indexOf(".tp-wait"));
  });

  it("sets the colour of a ready row's line quiet, and of a row that waits in the watch colour, each by one rule", () => {
    const color = (selector: string) => setting(tasksCss, "color").filter(([selectors]) => selectors.includes(selector)).map(([, value]) => value);
    expect(color(".tp-ready")).toEqual(["var(--ui-foreground-quiet)"]);
    expect(color(".tp-wait:not(.tp-ready)")).toEqual(["var(--ui-warning)"]);
  });
});

describe("the files panel's stylesheets", () => {
  it("have no at-rules that could move a rule out of effect, which this reading could not see", () => {
    for (const css of [treeCss, editorCss]) expect(css).not.toMatch(/@media|@supports|@layer|@container|@import/);
  });

  it("mark the selected row with an accent edge as well as its fill, and no other rule sets a shadow on a row", () => {
    // The one rule that sets box-shadow in the tree is the selected row's, hovered or not. A later rule that cancelled
    // the edge on hover (`.ft-row:hover { box-shadow: none }`) would add a second entry and fail here.
    expect(setting(treeCss, "box-shadow")).toEqual([[[".ft-selected", ".ft-row.ft-selected:hover"], "inset 2px 0 0 var(--ui-accent)"]]);
  });

  it("keep a row's icon at its size when the name beside it is long", () => {
    // a flex row shrinks what it can: without this a long name crushes the icon to a dot (seen in the real window)
    expect(setting(treeCss, "flex").filter(([selectors]) => selectors.includes(".ft-row svg"))).toEqual([[[".ft-row svg"], "none"]]);
  });

  it("draw the tab strip's scrollbar only while the strip is hovered or has focus inside it, and no other rule changes that", () => {
    // at rest the thumb is transparent: nothing is drawn beside the tabs; hovered or focused it is the panel's border colour
    const tabStrip = setting(editorCss, "scrollbar-color").filter(([selectors]) => selectors.some((s) => s.startsWith(".ed-tabs")));
    // exactly these two, in either order
    const byFirstSelector = (a: [string[], string], b: [string[], string]) => a[0][0].localeCompare(b[0][0]);
    const expected: Array<[string[], string]> = [
      [[".ed-tabs"], "transparent transparent"],
      [[".ed-tabs:hover", ".ed-tabs:focus-within"], "var(--ui-border) transparent"]
    ];
    expect([...tabStrip].sort(byFirstSelector)).toEqual(expected.sort(byFirstSelector));
    // (The order of the two rules does not matter: `:hover` and `:focus-within` outrank the plain class by specificity.)
  });
});

// Contrast, computed from the tokens themselves (work order 81a1a7f4). WCAG 1.4.3 asks 4.5:1 for text and 1.4.11 asks 3:1 for the edge of a
// control, because an input you cannot see the edge of is an input you cannot find. The ratios are worked out here, so a palette change that
// slips under either is a failure with the pair named.
describe("contrast", () => {
  const light = tokensCss.indexOf(':root[data-theme="light"]');
  const themes: Record<string, string> = { dark: tokensCss.slice(0, light), light: tokensCss.slice(light) };
  const hex = (block: string, name: string): string => {
    const found = block.match(new RegExp(`--ui-${name}:\\s*(#[0-9a-f]{6})\\b`, "i"));
    if (!found) throw new Error(`--ui-${name} is not a six-digit hex in this theme`);
    return found[1];
  };
  const luminance = (color: string): number => {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const ratio = (a: string, b: string): number => {
    const [x, y] = [luminance(a), luminance(b)];
    return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
  };
  const surfaces = ["canvas", "rail", "sidebar", "surface", "raised", "hover"];

  it("control edges reach 3:1 and every text token reaches 4.5:1 on every surface in both themes", () => {
    for (const [theme, block] of Object.entries(themes)) {
      for (const surface of surfaces) {
        const ground = hex(block, surface);
        expect(ratio(hex(block, "border-control"), ground), `${theme}: control edge on ${surface}`).toBeGreaterThanOrEqual(3);
        for (const text of ["foreground", "foreground-secondary", "foreground-muted", "foreground-quiet"]) {
          expect(ratio(hex(block, text), ground), `${theme}: ${text} on ${surface}`).toBeGreaterThanOrEqual(4.5);
        }
      }
      for (const status of ["success", "warning", "danger", "info", "action"]) {
        expect(ratio(hex(block, status), hex(block, `${status}-surface`)), `${theme}: ${status} on its surface`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it("inputs, selects, textareas and buttons draw their edge with the control token, not a divider token", () => {
    const rule = /([^{}@]+)\{([^{}]*)\}/g;
    for (const path of cssFiles(fileURLToPath(new URL("../", import.meta.url)))) {
      if (path.endsWith("tokens.css")) continue;
      const css = readFileSync(path, "utf8");
      for (const [, selector, body] of css.matchAll(rule)) {
        if (!/(^|[\s>+~,.#\]):])(input|select|textarea|button)\b/.test(selector.replace(/\[[^\]]*\]/g, ""))) continue;
        const edge = body.match(/(^|[;\s])border(-color)?:[^;]*var\(--ui-border(-subtle)?\)/);
        expect(edge, `${path}: ${selector.trim().replace(/\s+/g, " ")} draws a control edge with a divider token`).toBeNull();
      }
    }
  });
});

// The type and spacing scales (work order 1e928738). A size or a gap that is not on the scale is one more value to remember and one more
// way for two panels to differ by a pixel nobody chose. Sizes come from the tokens; spacing comes from the tokens too, apart from 0 and a
// 1px hairline. The off-scale values still in the stylesheets are counted, and the count may only go down.
describe("the type and spacing scales", () => {
  const sources = () =>
    cssFiles(fileURLToPath(new URL("../", import.meta.url)))
      .filter((path) => !path.endsWith("tokens.css"))
      .map((path) => ({ path, css: readFileSync(path, "utf8").replace(/\/\*[\s\S]*?\*\//g, "") }));
  const declarations = (css: string, property: RegExp): string[] => [...css.matchAll(new RegExp(`(?:^|[;{\\s])(${property.source})\\s*:\\s*([^;}]+)`, "g"))].map((match) => match[0].trim());

  it("no stylesheet declares a raw font size", () => {
    for (const { path, css } of sources()) {
      for (const declaration of declarations(css, /font-size/)) {
        expect(declaration, `${path}: ${declaration}`).not.toMatch(/font-size\s*:\s*[^;]*\d(px|rem|em)\b/);
      }
    }
  });

  const ON_SCALE = new Set([2, 4, 6, 8, 10, 12, 16, 24]);
  /** The ratchet: off-scale pixel values left in padding, margin and gap. Lower it when one is moved onto the scale; never raise it. */
  const OFF_SCALE_LEFT = 66;
  const pixelValues = (declaration: string): number[] =>
    [...declaration.replace(/var\([^)]*\)/g, "").matchAll(/(?<![-\w.])(\d+(?:\.\d+)?)px\b/g)].map((match) => Number(match[1]));

  it("no stylesheet declares raw spacing pixels that are on the scale, and the off-scale ones only go down", () => {
    let offScale = 0;
    for (const { path, css } of sources()) {
      for (const declaration of declarations(css, /(?:padding|margin)(?:-[a-z]+)?|(?:row-|column-)?gap/)) {
        for (const value of pixelValues(declaration)) {
          expect(ON_SCALE.has(value), `${path}: ${declaration} (${value}px is on the scale: use its token)`).toBe(false);
          if (value > 1) offScale++;
        }
      }
    }
    expect(offScale).toBeLessThanOrEqual(OFF_SCALE_LEFT);
  });
});

// Target size (work order 752e0fe9). WCAG 2.2 asks 24px for anything that is pressed. A control drawn smaller than that keeps its look and
// gets a hit area of 24px through an `::after` rule instead, and says so here; everything else is simply 24px.
describe("target size", () => {
  const FLOOR = 24;
  const HIT_AREA = [".timeline-gantt-span", ".timeline-gantt-marker", ".wp-resize"];
  const CONTROL_CLASS = /\.(ed-close|wc-thread-menu|wc-thread-delete|tb-project|timeline-gantt-span|timeline-gantt-marker|timeline-flow-node|wp-resize)\b/;
  const isControl = (selector: string) => !selector.includes("::") && !/\bsvg\b/.test(selector) && (/(^|[\s>+~,.#\]):])(input|select|textarea|button)\b/.test(selector.replace(/\[[^\]]*\]/g, "")) || CONTROL_CLASS.test(selector));
  const everything = cssFiles(fileURLToPath(new URL("../", import.meta.url))).map((path) => ({ path, css: readFileSync(path, "utf8").replace(/\/\*[\s\S]*?\*\//g, "") }));

  it("no button, input, select or tab is declared shorter than 24px", () => {
    for (const { path, css } of everything) {
      for (const [, selector, body] of css.matchAll(/([^{}@]+)\{([^{}]*)\}/g)) {
        const name = selector.trim().replace(/\s+/g, " ");
        if (!isControl(name)) continue;
        for (const [, property, value] of body.matchAll(/(?:^|[;\s])((?:min-)?(?:height|width)|block-size|inline-size)\s*:\s*(\d+)px/g)) {
          if (Number(value) >= FLOOR || Number(value) <= 1) continue;
          if (property === "min-width" && /timeline-gantt-span/.test(name)) continue; // a span of no length is still a span: a minimum, not a size
          const hit = HIT_AREA.find((cls) => name.includes(cls));
          const gives = hit && everything.some(({ css: other }) => new RegExp(`${hit.replace(".", "\\.")}::after\\s*\\{[^}]*inset`).test(other));
          expect(gives, `${path}: ${name} sets ${property}: ${value}px, under ${FLOOR}px, and gives no ::after hit area`).toBe(true);
        }
      }
    }
  });
});

// Motion (work order be6e4eef). This is a work tool: motion only explains a change of state, so it is short and it is the same everywhere.
// Durations and easing come from tokens, and one rule at the top turns all of it off for anyone who asks for less motion.
describe("motion", () => {
  const sheets = () =>
    cssFiles(fileURLToPath(new URL("../", import.meta.url)))
      .filter((path) => !path.endsWith("tokens.css"))
      .map((path) => ({ path, css: readFileSync(path, "utf8").replace(/\/\*[\s\S]*?\*\//g, "") }));

  it("every transition and animation uses the motion tokens", () => {
    for (const { path, css } of sheets()) {
      for (const [, property, value] of css.matchAll(/(?:^|[;{\s])(transition|animation)\s*:\s*([^;}]+)/g)) {
        const text = value.trim();
        const bare = text.replace(/var\([^)]*\)/g, "");
        if (/^none\b/.test(text)) continue;
        // an endless sweep has no duration to share and no ease: it is linear on purpose
        if (/\blinear\s+infinite\b/.test(text)) continue;
        expect(bare, `${path}: ${property}: ${text} has a raw duration`).not.toMatch(/(?<![-\w.])\d+(\.\d+)?m?s\b/);
        expect(bare, `${path}: ${property}: ${text} uses a built-in easing`).not.toMatch(/\b(ease|ease-in|ease-out|ease-in-out|linear)\b/);
        expect(text, `${path}: ${property}: ${text} names no duration token`).toMatch(/var\(--ui-duration-/);
      }
    }
  });

  it("reduced motion turns off every transition and animation, in one place", () => {
    const found = sheets().filter(({ css }) => css.includes("prefers-reduced-motion"));
    expect(found.map(({ path }) => path.split(/[\\/]/).pop())).toEqual(["seam.css"]);
    const css = found[0].css;
    const block = css.slice(css.indexOf("prefers-reduced-motion"));
    expect(block).toMatch(/\*,\s*\*::before,\s*\*::after/);
    expect(block).toMatch(/animation-duration:\s*0\.01ms\s*!important/);
    expect(block).toMatch(/transition-duration:\s*0\.01ms\s*!important/);
    expect(block).toMatch(/scroll-behavior:\s*auto\s*!important/);
  });
});

// Fonts (work order b75f36d7). The design names Inter and JetBrains Mono; a name nothing loads is a font the owner's machine picks for you. Both
// ship with the app, from local files, and the stack still ends in system fonts for any character the Latin subset does not have.
describe("fonts", () => {
  const fontsCss = read("../fonts.css");
  const stack = (name: string) => tokensCss.match(new RegExp(`--ui-${name}:\\s*([^;]+);`))?.[1] ?? "";

  it("the named fonts are bundled from files that exist, and the stack keeps system fallbacks", () => {
    for (const family of ["Inter", "JetBrains Mono"]) {
      expect(fontsCss, family).toContain(`font-family: "${family}"`);
    }
    const files = [...fontsCss.matchAll(/url\("([^"]+\.woff2)"\)/g)].map((match) => match[1]);
    expect(files.length).toBeGreaterThanOrEqual(3);
    for (const file of files) {
      expect(() => readFileSync(new URL(file, new URL("../fonts.css", import.meta.url))), file).not.toThrow();
      expect(file, "bundled, not fetched").not.toMatch(/^https?:/);
    }
    expect([...fontsCss.matchAll(/font-display:\s*(\w+)/g)].map((match) => match[1]).every((value) => value === "swap")).toBe(true);
    expect(stack("font")).toMatch(/^Inter,.*system-ui.*sans-serif$/);
    expect(stack("font-code")).toMatch(/^"JetBrains Mono",.*monospace$/);
    expect(read("../main.tsx")).toContain('import "./fonts.css";');
  });

  it("buttons in the first-run dialog, the Gate panel, the palette, Workflows and Verified runs have the app's button look, and their selects have a field look, not the browser's", () => {
    // seen in the running window: these three had no button rule, so they drew as flat grey browser buttons (and the Gate heading at display size)
    const rules = [...shellFull.matchAll(/([^{}]+)\{([^}]*)\}/g)].map((match) => ({ selector: match[1], body: match[2] }));
    const look = rules.find((rule) => [".gate-panel button", ".onboarding-dialog button", ".cp-dialog button.cp-link", ".workflows-panel button", ".studio-run-panel button"].every((part) => rule.selector.includes(part)));
    expect(look, "one rule that names all five").toBeDefined();
    expect(look!.body).toContain("border: 1px solid var(--ui-border-control)");
    expect(look!.body).toContain("background: transparent");
    expect(read("./GatePanel/GatePanel.css")).toMatch(/\.gp-head h2[^{]*\{[^}]*font-size: var\(--ui-type-/);
    // and the same for the selects found with the browser's look in the Workflows panel, the Verified runs panel and the hand-offs filter
    const field = rules.find((rule) => [".wf-saved select", ".studio-run-panel select", ".ap-filter select"].every((part) => rule.selector.includes(part)) && rule.body.includes("appearance: none"));
    expect(field, "one rule that names all three selects").toBeDefined();
    expect(field!.body).toContain("border: 1px solid var(--ui-border-control)");
  });

  it("keeps the top bar's tab strip to six icon tabs wide with no scrollbar of its own, so Search is not squeezed", () => {
    // seen in the running window: six open layouts gave the strip a scrollbar inside the bar and Search shrank to about 140px
    const rule = [...read("./TopBar/TopBar.css").matchAll(/([^{}]+)\{([^}]*)\}/g)].find((match) => match[1].trim() === ".tb-tabs");
    expect(rule, "the .tb-tabs rule").toBeDefined();
    expect(rule![2]).toMatch(/max-width: \d+px/);
    expect(rule![2]).toContain("scrollbar-width: none");
    expect(rule![2]).not.toContain("flex: 1");
  });

  it("keeps the top bar usable in a narrow window: a shorter project name below 1000px, and a window that cannot be made narrower than 640px", () => {
    // seen in the running window: at 900px the project buttons overlapped the tabs, at 720px they overlapped Search, and at 560px More and Account were off the edge
    expect(read("./TopBar/TopBar.css")).toMatch(/@media \(max-width: 999px\) \{\s*\.tb-project \{[^}]*max-width: 96px/);
    const window = JSON.parse(readFileSync(new URL("../../src-tauri/tauri.conf.json", import.meta.url), "utf8")).app.windows[0];
    expect(window.minWidth).toBeGreaterThanOrEqual(640);
    // the project group may not shrink below its own buttons (they spilled over the tab strip at 640px)
    const projects = [...read("./TopBar/TopBar.css").matchAll(/([^{}]+)\{([^}]*)\}/g)].find((match) => match[1].trim() === ".tb-projects");
    expect(projects![2]).not.toContain("min-width: 0");
  });

  it("draws every panel's heading at the one panel-heading size, and a bare h2 at that size, not the 34px display size", () => {
    // seen in the running window: the panels drew their h2 at 12, 13, 14, 17 and 18px, one above its own page's h1, and a new h2 fell back to 34px
    const sizeOf = (file: string, selector: string) =>
      [...read(file).matchAll(/([^{}]+)\{([^}]*)\}/g)].filter((match) => match[1].trim() === selector).map((match) => /font-size:\s*([^;]+)/.exec(match[2])?.[1]?.trim()).find(Boolean);
    expect(sizeOf("../styles.css", "h2")).toBe("var(--ui-type-panel-heading)");
    for (const [file, selector] of [
      ["./AgentsPanel/AgentsPanel.css", ".ap-head h2"],
      ["./AuditLogPanel/AuditLogPanel.css", ".al-head h2"],
      ["./ConnectionsPanel/ConnectionsPanel.css", ".cp-head h2"],
      ["./GatePanel/GatePanel.css", ".gp-head h2"],
      ["./SessionsPanel/SessionsPanel.css", ".sp-head h2"],
      ["./TasksPanel/TasksPanel.css", ".tp-head h2"],
      ["./WorkflowsPanel/WorkflowsPanel.css", ".wf-head h2"],
      ["./StudioRunPanel/StudioRunPanel.css", ".sr-head h2"],
      ["./Analytics/AnalyticsWorkspace.css", ".analytics-heading h2"],
    ]) expect(sizeOf(file, selector), selector).toBe("var(--ui-type-panel-heading)");
  });

  it("styles the command palette's input itself, so it is not the browser's grey default box", () => {
    // seen in the running window: a flat grey (59,59,59) box in a dialog of (27,31,34), at the browser's 13.33px
    const rule = [...read("./CommandPalette/CommandPalette.css").matchAll(/([^{}]+)\{([^}]*)\}/g)].find((match) => match[1].trim() === ".cp-input");
    expect(rule, "the .cp-input rule").toBeDefined();
    for (const property of ["background-color", "color", "border", "font"]) expect(rule![2], property).toContain(property + ":");
  });

  it("places the top bar's Add tab menu with position: fixed, because the bar clips whatever hangs below it", () => {
    // seen in the running window: the menu opened (it had a size and a place) and was not drawn at all; jsdom does not clip
    const rule = [...read("./TopBar/TopBar.css").matchAll(/([^{}]+)\{([^}]*)\}/g)].find((match) => match[1].trim() === ".tb-add > div");
    expect(rule, "the .tb-add > div rule").toBeDefined();
    expect(rule![2]).toContain("position: fixed");
  });

  it("narrows the Command Center's side columns before it stacks them, so the chat column keeps room", () => {
    // seen in the running window: at 800px with a panel open the side columns took 280px and 260px and the chat was about 155px
    const css = read("./SessionsPanel/ConversationsPanel.css");
    const block = /@container threads \(max-width: 900px\) \{([^}]*)\}/.exec(css);
    expect(block, "a container rule at 900px").not.toBeNull();
    expect(block![1]).toContain(".wc-layout-command .wc-layout");
    expect(block![1]).toMatch(/minmax\(160px, 200px\) minmax\(0, 1fr\) minmax\(160px, 200px\)/);
    expect(css.indexOf("max-width: 900px")).toBeLessThan(css.indexOf("@container threads (max-width: 720px)"));
  });

  it("gives every icon button one default size, and every editor toolbar button the same quiet look", () => {
    // seen in the running window: the editor's Save all, Wrap and A-/A+ had no size rule and showed as large grey browser buttons beside the outlined Save
    expect(read("../styles.css")).toMatch(/:where\(button\.icon-button\) \{[^}]*width: 28px;[^}]*height: 28px;/);
    const tsx = read("./Editor/Editor.tsx");
    for (const label of ["Save all", "Wrap long lines", "Smaller text", "Larger text"]) {
      expect(tsx, label).toMatch(new RegExp(`className="[^"]*ed-tool[^"]*"[^>]*aria-label="${label}"`));
    }
  });
});
