// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { TopBar } from "../TopBar/TopBar";

afterEach(() => cleanup());

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("Account dialog", () => {
  it("opens from the account icon and keeps each profile's sign-in and vault token off the page after save", async () => {
    const calls: string[] = [];
    const profiles = {
      list: async () => ({
        active: "machine",
        profiles: [
          { id: "machine", name: "This computer", isolated: false },
          { id: "p1", name: "Work", isolated: true }
        ]
      }),
      create: async (name: string) => {
        calls.push(`create ${name}`);
        return { id: "p2", name, isolated: true };
      },
      select: async (id: string) => {
        calls.push(`select ${id}`);
      },
      githubStatus: async () => ({ signed_in: true, account: "octocat" }),
      signIn: async (tool: string) => {
        calls.push(`sign-in ${tool}`);
      },
      saveToken: async (entry: string, value: string) => {
        calls.push(`token ${entry} ${value.length}`);
      }
    };
    render(<TopBar panel={null} onToggle={() => {}} profiles={profiles} />);
    const account = screen.getByRole("button", { name: "Account" });
    expect(account.textContent).toBe("");
    expect(account.getAttribute("aria-pressed")).toBe("false");
    expect(screen.queryByRole("dialog", { name: "Account" })).toBeNull();
    fireEvent.click(account);
    expect(screen.getByRole("dialog", { name: "Account" })).toBeTruthy();
    expect(account.getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("region", { name: "Account profiles" })).toBeTruthy();
    expect(await screen.findByRole("option", { name: "This computer" })).toBeTruthy();
    expect((screen.getByLabelText("Account profile") as HTMLSelectElement).value).toBe("machine");
    expect(screen.getByText(/A gate profile on an agent is separate/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Account profile"), { target: { value: "p1" } });
    await settle();
    expect(calls).toContain("select p1");

    fireEvent.click(screen.getByRole("tab", { name: "Sign-in" }));
    expect(await screen.findByText("GitHub CLI: signed in as octocat")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Sign in to GitHub" }));
    await settle();
    expect(calls).toContain("sign-in github");
    fireEvent.click(screen.getByRole("button", { name: "Sign in to 1Password" }));
    await settle();
    expect(calls).toContain("sign-in 1password");

    fireEvent.click(screen.getByRole("tab", { name: "Vaults" }));
    fireEvent.change(screen.getByLabelText("Bitwarden machine-account token"), { target: { value: "bws-secret-value" } });
    fireEvent.click(screen.getByRole("button", { name: "Save Bitwarden token" }));
    await settle();
    expect(calls).toContain("token bws-access-token 16");
    expect(document.body.textContent).not.toContain("bws-secret-value");

    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog", { name: "Account" })).toBeNull();
  });
});
