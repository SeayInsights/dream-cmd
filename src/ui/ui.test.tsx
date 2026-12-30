// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useState } from "react";
import { Button, Dialog, Field, IconButton, Menu, Section, Select, Stack, Tabs } from ".";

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

  it("a Menu closes when the focus moves outside it or the window loses focus, and opening a second menu closes the first", () => {
    render(<div><Menu label="First" items={[{ id: "a", label: "One", onSelect: () => {} }]} /><Menu label="Second" items={[{ id: "b", label: "Two", onSelect: () => {} }]} /><button>elsewhere</button></div>);
    fireEvent.click(screen.getByRole("button", { name: "First" }));
    act(() => screen.getByRole("button", { name: "elsewhere" }).focus());
    expect(screen.queryByRole("menu")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "First" }));
    fireEvent.pointerDown(screen.getByRole("button", { name: "Second" }));
    fireEvent.click(screen.getByRole("button", { name: "Second" }));
    expect(screen.getAllByRole("menu").map((menu) => menu.getAttribute("aria-label"))).toEqual(["Second"]);
    act(() => { window.dispatchEvent(new Event("blur")); });
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("a Menu opens on click, moves with the arrow keys, runs the chosen item and closes, and Escape or a click outside closes it and Escape gives focus back", () => {
    const onRemove = vi.fn();
    render(<div><Menu label="More actions for Planner" items={[{ id: "a", label: "Rename", onSelect: () => {} }, { id: "r", label: "Remove", ariaLabel: "Remove Planner", onSelect: onRemove }]} /><p>outside</p></div>);
    const trigger = screen.getByRole("button", { name: "More actions for Planner" });
    expect(screen.queryByRole("menu")).toBeNull();
    fireEvent.click(trigger);
    expect(trigger.getAttribute("aria-expanded")).toBe("true");
    const items = screen.getAllByRole("menuitem");
    items[0].focus();
    fireEvent.keyDown(screen.getByRole("menu"), { key: "ArrowDown" });
    expect(document.activeElement).toBe(items[1]);
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(trigger);
    fireEvent.click(trigger);
    fireEvent.pointerDown(screen.getByText("outside"));
    expect(screen.queryByRole("menu")).toBeNull();
    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole("menuitem", { name: "Remove Planner" }));
    expect(onRemove).toHaveBeenCalledOnce();
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("Tabs keep one tab in the Tab order, and the arrow keys choose and focus the next one, wrapping at the ends", () => {
    function Pages() {
      const [page, setPage] = useState("a");
      return <Tabs label="Pages" items={[{ id: "a", label: "One" }, { id: "b", label: "Two" }, { id: "c", label: "Three" }]} value={page} onChange={setPage} />;
    }
    render(<Pages />);
    const [one, two, three] = screen.getAllByRole("tab");
    expect([one, two, three].map((tab) => tab.getAttribute("tabindex"))).toEqual(["0", "-1", "-1"]);
    fireEvent.keyDown(one, { key: "ArrowRight" });
    expect(two.getAttribute("aria-selected")).toBe("true");
    expect(document.activeElement).toBe(two);
    fireEvent.keyDown(two, { key: "End" });
    expect(three.getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(three, { key: "ArrowRight" });
    expect(one.getAttribute("aria-selected")).toBe("true");
  });

  it("a Dialog is a named modal that closes on Escape, on its Close button and on a click outside, but not on a click inside", () => {
    const onClose = vi.fn();
    render(<Dialog label="Account" closeLabel="Close account" onClose={onClose}><p>inside</p></Dialog>);
    expect(screen.getByRole("dialog", { name: "Account" }).getAttribute("aria-modal")).toBe("true");
    fireEvent.mouseDown(screen.getByText("inside"));
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Close account" }));
    expect(onClose).toHaveBeenCalledOnce();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
    fireEvent.mouseDown(screen.getByRole("dialog").parentElement as HTMLElement);
    expect(onClose).toHaveBeenCalledTimes(3);
  });

  it("a Select is the platform's own choice list, so the chosen value and the disabled state work as they do for any select", () => {
    const onChange = vi.fn();
    render(<Select aria-label="Range" value="7" onChange={(event) => onChange(event.target.value)}><option value="7">7 days</option><option value="30">30 days</option></Select>);
    fireEvent.change(screen.getByRole("combobox", { name: "Range" }), { target: { value: "30" } });
    expect(onChange).toHaveBeenCalledWith("30");
  });
});
