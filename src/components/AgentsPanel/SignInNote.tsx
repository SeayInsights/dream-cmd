import { useState } from "react";
import type { useSignIn } from "./useSignIn";
import { Button } from "../../ui";
import "./SignInNote.css";

/** What a CLI's log prints on its own line: `I1229 11:40:24.735214 1 browser.go:58] ...` (glog). It is for the CLI's author. */
const LOG_LINE = /^[IWEF]\d{4} \d\d:\d\d:\d\d\.\d+\s+\d+\s+\S+:\d+\]/;
const LINK = /https:\/\/[^\s]+/;
const TRAILING = /[.,;)\]>"']+$/;
const ASKS_FOR_CODE = /paste the (authorization )?code/i;

/** The text the person reads, the link it holds (if any), and whether it is waiting for a pasted code. */
export function readSignInText(text: string): { lines: string[]; link: string | null; asksForCode: boolean } {
  const all = text.split("\n").map((line) => line.trim()).filter(Boolean);
  const kept = all.filter((line) => !LOG_LINE.test(line));
  let link: string | null = null;
  const lines = (kept.length > 0 ? kept : all).flatMap((line) => {
    const found = LINK.exec(line);
    if (!found) return [line];
    link ??= found[0].replace(TRAILING, "");
    const rest = `${line.slice(0, found.index)}${line.slice(found.index + found[0].length)}`.trim();
    return rest === "" ? [] : [rest];
  });
  return { lines, link, asksForCode: ASKS_FOR_CODE.test(text) };
}

const hostOf = (link: string): string => {
  try { return new URL(link).host; } catch { return "the sign-in page"; }
};

/**
 * What a CLI sign-in printed, for a person: the sentences as text, the link as a button that opens it in the browser (with a
 * copy button), and, while the CLI waits for the code the browser shows, a box to paste it into. The CLI's own log lines and
 * the long address are not shown.
 */
export function SignInNote({ text, tool, signIn, className = "", role }: { text: string; tool: string | null; signIn: Pick<ReturnType<typeof useSignIn>, "pending" | "openLink" | "submitCode" | "canOpenLink" | "canSubmitCode">; className?: string; role?: "status" }) {
  const read = readSignInText(text);
  const { link, asksForCode } = read;
  const [code, setCode] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [sending, setSending] = useState(false);
  const running = tool !== null && signIn.pending === tool;
  // once it has ended the instructions are done with: what is left is what happened
  const asked = read.lines.findIndex((line) => ASKS_FOR_CODE.test(line));
  const lines = !running && asksForCode && asked >= 0 ? read.lines.slice(asked + 1) : read.lines;
  const fail = (reason: unknown) => setProblem(reason instanceof Error ? reason.message : typeof reason === "object" && reason !== null && "message" in reason ? String((reason as { message: unknown }).message) : String(reason));
  return (
    <div className={`signin-note ${className}`.trim()} role={role}>
      {lines.map((line, index) => <p key={index}>{line}</p>)}
      {link !== null && running && signIn.canOpenLink && tool !== null ? (
        <p className="signin-link">
          <Button onClick={() => { setProblem(null); signIn.openLink(tool).catch(fail); }}>Open sign-in page</Button>
          <span className="signin-host" title={link}>{hostOf(link)}</span>
          <Button onClick={() => { void navigator.clipboard?.writeText(link).then(() => setCopied(true), () => setProblem("The link could not be copied.")); }}>{copied ? "Copied" : "Copy link"}</Button>
        </p>
      ) : null}
      {asksForCode && running && signIn.canSubmitCode && tool !== null ? (
        <form
          className="signin-code"
          onSubmit={(event) => {
            event.preventDefault();
            if (sending) return;
            setProblem(null);
            setSending(true);
            signIn.submitCode(tool, code).then(() => setCode(""), fail).finally(() => setSending(false));
          }}
        >
          <label>
            <span>Code from the browser</span>
            <input type="text" value={code} autoComplete="off" spellCheck={false} placeholder="Paste the code, or the address of the page you land on" onChange={(event) => setCode(event.target.value)} />
          </label>
          <Button type="submit" disabled={code.trim() === "" || sending}>Send code</Button>
        </form>
      ) : null}
      {problem !== null ? <p className="signin-problem" role="alert">{problem}</p> : null}
    </div>
  );
}
