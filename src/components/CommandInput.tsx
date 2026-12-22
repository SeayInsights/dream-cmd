import type { FormEvent } from "react";
import { TerminalSquare } from "lucide-react";

interface CommandInputProps {
  draft: string;
  onDraftChange: (draft: string) => void;
  onContinue: () => void;
}

/** Collects an instruction for review in Sessions; submitting this form never executes it. */
export function CommandInput({ draft, onDraftChange, onContinue }: CommandInputProps) {
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (draft.trim()) onContinue();
  };

  return (
    <form className="command-input" onSubmit={submit}>
      <label htmlFor="command-input-text">Command</label>
      <input
        id="command-input-text"
        type="text"
        value={draft}
        onChange={(event) => onDraftChange(event.target.value)}
        aria-describedby="command-input-hint"
        placeholder="Describe what you want to do…"
      />
      <span id="command-input-hint" className="command-input-hint">Review in Sessions before sending</span>
      <button type="submit" disabled={!draft.trim()}>
        <TerminalSquare size={16} aria-hidden="true" />
        Continue in Sessions
      </button>
    </form>
  );
}
