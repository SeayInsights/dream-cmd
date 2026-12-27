// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { FakeFsClient } from "../../fs/fakeFs";
import { FilesPanel } from "../FilesPanel";

afterEach(() => cleanup());
const settle = (ms = 0) => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, ms))));

async function mount(files: Record<string, string>) {
  const client = new FakeFsClient(files);
  render(<FilesPanel client={client} initialRoot="C:/work" />);
  await settle();
  return client;
}
const pressCtrl = (key: string, shift = false) => { fireEvent.keyDown(document.querySelector(".files-panel")!, { key, ctrlKey: true, shiftKey: shift }); };

describe("Quick open and search", () => {
  it("opens with Ctrl+P, finds a file by part of its name as you type, and opens it in the editor", async () => {
    const client = await mount({ "src/main.ts": "const main = 1;\n", "docs/readme.md": "# hi" });
    pressCtrl("p");
    await settle();
    expect(screen.getByRole("dialog", { name: "Go to file" })).toBeTruthy();
    fireEvent.change(screen.getByLabelText("File name"), { target: { value: "main" } });
    await settle(200);
    expect(screen.getByRole("list", { name: "Results" }).textContent).toContain("main.ts");
    fireEvent.keyDown(screen.getByLabelText("File name"), { key: "Enter" });
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(client.readCalls.at(-1)?.path).toBe("src/main.ts");
    expect(screen.getByRole("tab", { name: /main.ts/ })).toBeTruthy();
  });

  it("searches the text of the files on Enter and opens the file of the hit chosen", async () => {
    const client = await mount({ "a.txt": "one\nthe needle\n", "b.txt": "nothing" });
    pressCtrl("f", true);
    await settle();
    expect(screen.getByRole("dialog", { name: "Search in files" })).toBeTruthy();
    const box = screen.getByLabelText("Text to find");
    fireEvent.change(box, { target: { value: "needle" } });
    await settle(200);
    expect(client.opCalls.filter((c) => c.startsWith("search")), "searching waits for Enter").toEqual([]);
    fireEvent.keyDown(box, { key: "Enter" });
    await settle();
    expect(screen.getByRole("list", { name: "Results" }).textContent).toContain("a.txt:2");
    fireEvent.click(screen.getByRole("button", { name: /a\.txt:2/ }));
    await settle();
    expect(client.readCalls.at(-1)?.path).toBe("a.txt");
  });

  it("closes with Escape and says when nothing matches", async () => {
    await mount({ "a.txt": "x" });
    pressCtrl("p");
    await settle();
    fireEvent.change(screen.getByLabelText("File name"), { target: { value: "zzz" } });
    await settle(200);
    expect(screen.getByText("Nothing found.")).toBeTruthy();
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
