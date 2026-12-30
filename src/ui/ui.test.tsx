// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Button, Field, IconButton, Section, Stack } from ".";

afterEach(cleanup);

describe("the shared controls", () => {
  it("a Button never submits a form unless it is told to, and a disabled one does nothing", () => {
    const onSubmit = vi.fn((event: { preventDefault: () => void }) => event.preventDefault());
    const onClick = vi.fn();
    render(<form onSubmit={onSubmit}><Button onClick={onClick}>Plain</Button><Button type="submit" variant="primary">Save</Button><Button disabled onClick={onClick}>Off</Button></form>);
    fireEvent.click(screen.getByRole("button", { name: "Plain" }));
    expect(onSubmit).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(onSubmit).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: "Off" }));
    expect(onClick).toHaveBeenCalledOnce();
  });

  it("an IconButton is named by its label, which is also its tooltip, and hides the icon from assistive technology", () => {
    render(<IconButton label="Refresh"><svg data-testid="icon" /></IconButton>);
    const button = screen.getByRole("button", { name: "Refresh" });
    expect(button.getAttribute("title")).toBe("Refresh");
    expect(screen.getByTestId("icon").closest("[aria-hidden]")?.getAttribute("aria-hidden")).toBe("true");
  });

  it("a Field ties its label, hint and error to the control, and marks it invalid only when there is an error", () => {
    const { rerender } = render(<Field label="Name" hint="Shown to the other agents.">{(control) => <input {...control} />}</Field>);
    const input = screen.getByLabelText("Name");
    expect(input.getAttribute("aria-describedby")).toContain("hint");
    expect(input.getAttribute("aria-invalid")).toBeNull();
    rerender(<Field label="Name" hint="Shown to the other agents." error="A name is needed.">{(control) => <input {...control} />}</Field>);
    expect(screen.getByRole("alert").textContent).toBe("A name is needed.");
    expect(screen.getByLabelText("Name").getAttribute("aria-invalid")).toBe("true");
    expect(screen.getByLabelText("Name").getAttribute("aria-describedby")?.split(" ")).toHaveLength(2);
  });

  it("a Section is a named region with its actions beside the title, and a Stack takes its gap from the spacing scale", () => {
    render(<Section title="Rules" description="What you kept." actions={<Button>Add</Button>}><Stack gap="3" row><span>a</span><span>b</span></Stack></Section>);
    const region = screen.getByRole("region", { name: "Rules" });
    expect(region.querySelector("h3")?.textContent).toBe("Rules");
    expect(screen.getByRole("button", { name: "Add" })).toBeTruthy();
    expect((screen.getByText("a").parentElement as HTMLElement).style.gap).toBe("var(--ui-space-3)");
  });
});
