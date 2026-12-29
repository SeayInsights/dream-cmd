// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SignInNote, readSignInText } from "./SignInNote";

afterEach(cleanup);

// what `agy acp --login` printed in the running app
const LINK = "https://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=1071006060591-tmhssin2h21lcre235vtolojh4g403ep.apps.googleusercontent.com&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fcloud-platform";
const PRINTED = [
  "I1229 11:40:24.707409 1 composite_token_storage.go:261] Using file-based token storage because AGY_CLI_FORCE_FILE_TOKEN_STORAGE is set",
  "I1229 11:40:24.735214 1 browser.go:58] consumerOAuth: starting OAuth flow",
  "Open this link in a browser to log in with Google:",
  LINK,
  "Then paste the authorization code, or the full URL of the page you land on, and press Enter:"
].join("\n");

const hook = (over: Record<string, unknown> = {}) => ({ pending: "antigravity", canOpenLink: true, canSubmitCode: true, openLink: vi.fn(async () => {}), submitCode: vi.fn(async () => {}), ...over }) as never;

describe("a CLI sign-in's text", () => {
  it("keeps the sentences, takes the link out of the text, and drops the CLI's log lines", () => {
    const read = readSignInText(PRINTED);
    expect(read.link).toBe(LINK);
    expect(read.asksForCode).toBe(true);
    expect(read.lines).toEqual(["Open this link in a browser to log in with Google:", "Then paste the authorization code, or the full URL of the page you land on, and press Enter:"]);
  });

  it("shows an Open button and a box for the code while the sign-in waits, and sends what was pasted", async () => {
    const signIn = hook();
    render(<SignInNote text={PRINTED} tool="antigravity" signIn={signIn} />);
    expect(screen.queryByText(/composite_token_storage/)).toBeNull();
    expect(document.body.textContent).not.toContain("client_id=");
    fireEvent.click(screen.getByRole("button", { name: "Open sign-in page" }));
    expect((signIn as { openLink: ReturnType<typeof vi.fn> }).openLink).toHaveBeenCalledWith("antigravity");
    expect(screen.getByText("accounts.google.com")).toBeTruthy();
    const send = screen.getByRole("button", { name: "Send code" }) as HTMLButtonElement;
    expect(send.disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Code from the browser"), { target: { value: " 4/0AbCd " } });
    fireEvent.click(send);
    await waitFor(() => expect((signIn as { submitCode: ReturnType<typeof vi.fn> }).submitCode).toHaveBeenCalledWith("antigravity", " 4/0AbCd "));
  });

  it("offers neither once the sign-in is no longer running", () => {
    render(<SignInNote text={PRINTED} tool="antigravity" signIn={hook({ pending: null })} />);
    expect(screen.queryByRole("button", { name: "Open sign-in page" })).toBeNull();
    expect(screen.queryByLabelText("Code from the browser")).toBeNull();
  });
});
