// @vitest-environment jsdom
import { cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Diff, MAX_RENDERED_LINES } from "./Diff";
import type { GitDiff } from "./gitClient";

afterEach(() => cleanup());

const diff = (text: string, over: Partial<GitDiff> = {}): GitDiff => ({ text, truncated: false, binary: false, notices: [], ...over });

const sample = [
  "diff --git a/src/a.ts b/src/a.ts",
  "index 1234567..89abcde 100644",
  "--- a/src/a.ts",
  "+++ b/src/a.ts",
  "@@ -1,3 +1,3 @@ function f() {",
  " unchanged",
  "-removed",
  "+added",
  "\\ No newline at end of file",
  ""
].join("\n");

const lineClass = (container: HTMLElement, text: string) => {
  const found = [...container.querySelectorAll(".git-diff-line")].find((el) => el.textContent === text);
  return found?.className.replace("git-diff-line", "").trim();
};

describe("Diff", () => {
  it("marks added, removed and unchanged lines, hunk headers and file headers each their own way", () => {
    const { container } = render(<Diff path="src/a.ts" diff={diff(sample)} loading={false} error={null} />);
    expect(lineClass(container, "+added")).toBe("add");
    expect(lineClass(container, "-removed")).toBe("del");
    expect(lineClass(container, " unchanged")).toBe("context");
    expect(lineClass(container, "@@ -1,3 +1,3 @@ function f() {")).toBe("hunk");
    expect(lineClass(container, "diff --git a/src/a.ts b/src/a.ts")).toBe("meta");
    expect(lineClass(container, "index 1234567..89abcde 100644")).toBe("meta");
    expect(lineClass(container, "--- a/src/a.ts"), "a file header is not a removed line").toBe("meta");
    expect(lineClass(container, "+++ b/src/a.ts"), "a file header is not an added line").toBe("meta");
    expect(lineClass(container, "\\ No newline at end of file")).toBe("meta");
  });

  it("treats a removed line that starts with dashes as a removed line once past the header", () => {
    const text = ["--- a/f", "+++ b/f", "@@ -1 +1 @@", "--- a comment that was removed", "+++ a plus line that was added"].join("\n");
    const { container } = render(<Diff path="f" diff={diff(text)} loading={false} error={null} />);
    expect(lineClass(container, "--- a comment that was removed")).toBe("del");
    expect(lineClass(container, "+++ a plus line that was added")).toBe("add");
  });

  it("starts again at each file's header when a diff covers more than one file", () => {
    const text = ["diff --git a/one b/one", "--- a/one", "+++ b/one", "@@ -1 +1 @@", "-x", "+y", "diff --git a/two b/two", "--- a/two", "+++ b/two", "@@ -1 +1 @@", "-p", "+q"].join("\n");
    const { container } = render(<Diff path="one" diff={diff(text)} loading={false} error={null} />);
    expect(lineClass(container, "--- a/two"), "the second file's header is not a removed line").toBe("meta");
    expect(lineClass(container, "+++ b/two")).toBe("meta");
    expect(lineClass(container, "-p")).toBe("del");
  });

  it("shows the text as text, never as markup", () => {
    const text = "@@ -1 +1 @@\n+<b>bold</b><img src=x onerror=alert(1)>";
    const { container } = render(<Diff path="f" diff={diff(text)} loading={false} error={null} />);
    expect(container.querySelector("b")).toBeNull();
    expect(container.querySelector("img")).toBeNull();
    expect(container.textContent).toContain("+<b>bold</b><img src=x onerror=alert(1)>");
  });

  it("keeps empty lines in the middle of a diff", () => {
    const { container } = render(<Diff path="f" diff={diff("@@ -1,3 +1,3 @@\n a\n \n b\n")} loading={false} error={null} />);
    expect(container.querySelectorAll(".git-diff-line")).toHaveLength(4);
  });

  it("says a file is binary instead of showing lines for it", () => {
    const { getByText, container } = render(
      <Diff path="img.bin" diff={diff("Binary files a/img.bin and b/img.bin differ\n", { binary: true })} loading={false} error={null} />
    );
    expect(getByText("Binary file: no text to show")).toBeTruthy();
    expect(container.querySelectorAll(".git-diff-line")).toHaveLength(0);
  });

  it("shows the notices that came with a diff, in the diff's own region, and none when there are none", () => {
    const told = diff(sample, { notices: ["Not run, for safety: this repository's filter \"kw\"."] });
    const { getByRole, queryByRole, rerender } = render(<Diff path="src/a.ts" diff={told} loading={false} error={null} />);
    expect(getByRole("region", { name: "Diff of src/a.ts" }).querySelector(".git-notices")?.textContent).toContain("filter \"kw\"");
    rerender(<Diff path="src/a.ts" diff={diff(sample)} loading={false} error={null} />);
    expect(queryByRole("list", { name: "Notices" })).toBeNull();
  });

  it("says when there is nothing to show, rather than showing a blank pane", () => {
    const { getByText } = render(<Diff path="f" diff={diff("")} loading={false} error={null} />);
    expect(getByText("No textual changes")).toBeTruthy();
  });

  it("says when the diff was cut by git's size limit", () => {
    const { getByText } = render(<Diff path="f" diff={diff("@@ -1 +1 @@\n+x\n", { truncated: true })} loading={false} error={null} />);
    expect(getByText("This diff is larger than the limit and ends here: only its beginning is shown")).toBeTruthy();
  });

  it("shows only the first lines of a very long diff and says how many there were", () => {
    const lines = Array.from({ length: MAX_RENDERED_LINES + 1000 }, (_, i) => `+line ${i}`);
    const { container, getByText } = render(<Diff path="f" diff={diff(["@@ -0,0 +1 @@", ...lines].join("\n"))} loading={false} error={null} />);
    expect(container.querySelectorAll(".git-diff-line")).toHaveLength(MAX_RENDERED_LINES);
    expect(getByText(`Showing the first ${MAX_RENDERED_LINES.toLocaleString("en-US")} of ${(MAX_RENDERED_LINES + 1001).toLocaleString("en-US")} lines`)).toBeTruthy();
  });

  it("shows loading and error states, and neither shows lines from a diff", () => {
    const loading = render(<Diff path="f" diff={null} loading={true} error={null} />);
    expect(loading.getByText("Loading diff…")).toBeTruthy();
    cleanup();
    const failed = render(<Diff path="f" diff={null} loading={false} error="that path is not allowed" />);
    expect(failed.getByRole("alert").textContent).toBe("Could not read the diff: that path is not allowed");
    expect(failed.container.querySelectorAll(".git-diff-line")).toHaveLength(0);
  });

  it("names the file in the region that holds it", () => {
    const { getByRole } = render(<Diff path="src/a.ts" diff={diff(sample)} loading={false} error={null} />);
    expect(getByRole("region", { name: "Diff of src/a.ts" })).toBeTruthy();
  });
});
