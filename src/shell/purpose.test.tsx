// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { OnboardingDialog } from "../components/OnboardingDialog/OnboardingDialog";
import { TopBar } from "../components/TopBar/TopBar";
import { PURPOSE } from "./purpose";

afterEach(() => cleanup());

const readme = (import.meta.glob("../../README.md", { query: "?raw", import: "default", eager: true }) as Record<string, string>)["../../README.md"] ?? "";
const profiles = {
  list: async () => ({ active: "machine", profiles: [{ id: "machine", name: "This computer", isolated: false }] }),
  githubStatus: async () => ({ signed_in: false, account: null }),
  signInRead: async () => ({ installed: false, signed_in: false, account: null, message: "", pending: false })
} as never;

describe("what Dream Command is for", () => {
  it("says the same one sentence in the README, the first-run dialog and the About page", () => {
    expect(PURPOSE.split(/(?<=\.)\s/)).toHaveLength(1);
    expect(readme.split("\n").find((line) => line.trim() !== "" && !line.startsWith("#"))).toContain(PURPOSE);

    render(<OnboardingDialog profiles={profiles} onDismiss={() => {}} />);
    expect(screen.getByRole("dialog", { name: "Welcome to Dream Command" }).textContent).toContain(PURPOSE);
    cleanup();

    render(<TopBar panel={null} onToggle={() => {}} profiles={profiles} />);
    fireEvent.click(screen.getByRole("button", { name: "Account" }));
    fireEvent.click(screen.getByRole("tab", { name: "About" }));
    expect(screen.getByRole("region", { name: "About Dream Command" }).textContent).toContain(PURPOSE);
  });
});
