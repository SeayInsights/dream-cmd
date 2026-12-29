// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Wizard } from "./Wizard";

afterEach(() => cleanup());

function Demo({ onSubmit = () => {}, onCancel = () => {} }: { onSubmit?: () => void; onCancel?: () => void }) {
  const [name, setName] = useState("");
  return (
    <Wizard
      label="New thing" submitLabel="Create thing" onSubmit={onSubmit} onCancel={onCancel}
      preview={<span>Preview of {name || "nothing"}</span>}
      steps={[
        { id: "name", title: "Name", ready: name.trim() !== "", content: <input aria-label="Thing name" value={name} onChange={(e) => setName(e.target.value)} />, summary: [{ label: "Name", value: name }] },
        { id: "extra", title: "Extra", content: <p>Optional extras</p>, summary: [{ label: "Extra", value: "none" }] }
      ]}
    />
  );
}

const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

describe("Wizard", () => {
  it("keeps Next off until the step is ready, and only the last step creates", () => {
    const onSubmit = vi.fn();
    render(<Demo onSubmit={onSubmit} />);
    expect((screen.getByRole("button", { name: "Next" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "Extra" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Thing name"), { target: { value: "alpha" } });
    expect(screen.getByText("Preview of alpha")).toBeTruthy();
    press("Next");
    press("Next");
    expect(onSubmit).not.toHaveBeenCalled();
    press("Create thing");
    expect(onSubmit).toHaveBeenCalledOnce();
  });

  it("lists every choice on Review and a Change link goes back to its step with the answer kept", () => {
    render(<Demo />);
    fireEvent.change(screen.getByLabelText("Thing name"), { target: { value: "alpha" } });
    press("Next");
    press("Next");
    expect(screen.getByText("alpha")).toBeTruthy();
    press("Change Name");
    expect((screen.getByLabelText("Thing name") as HTMLInputElement).value).toBe("alpha");
    expect(screen.queryByRole("button", { name: "Create thing" })).toBeNull();
    press("Next");
    press("Back");
    expect((screen.getByLabelText("Thing name") as HTMLInputElement).value).toBe("alpha");
  });
});
