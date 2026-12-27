// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ExportButton } from "./ExportButton";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

describe("ExportButton", () => {
  it("hands the owner a CSV file named as asked, made from the rows as they are when it is pressed", async () => {
    let blob: Blob | null = null;
    URL.createObjectURL = vi.fn((b: Blob) => { blob = b; return "blob:x"; }) as typeof URL.createObjectURL;
    URL.revokeObjectURL = vi.fn();
    const clicked: string[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) { clicked.push(this.download); });
    let value = "before";
    render(<ExportButton filename="things.csv" rows={() => [["name"], [value]]} />);
    value = "after, with a comma";
    fireEvent.click(screen.getByRole("button", { name: "Export CSV" }));
    expect(clicked).toEqual(["things.csv"]);
    const file = blob as unknown as Blob;
    expect(await file.text()).toBe('name\r\n"after, with a comma"\r\n');
    expect([...new Uint8Array(await file.arrayBuffer()).slice(0, 3)], "a byte order mark, so a spreadsheet reads it as UTF-8").toEqual([0xef, 0xbb, 0xbf]);
  });

  it("does nothing while disabled", () => {
    const create = vi.fn();
    URL.createObjectURL = create as unknown as typeof URL.createObjectURL;
    render(<ExportButton filename="x.csv" rows={() => []} disabled />);
    fireEvent.click(screen.getByRole("button", { name: "Export CSV" }));
    expect(create).not.toHaveBeenCalled();
  });
});
