import { useCallback, useEffect, useRef, useState } from "react";

/**
 * A small, honest "done": what just happened, for a moment, in words. Beside an action whose only other sign is a dot going away or a button
 * changing state. The live region is always in the page (empty until something is said), so the first message is announced too.
 */
export function useStatusCue(ms = 2500): [string | null, (words: string) => void] {
  const [text, setText] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const say = useCallback(
    (words: string) => {
      if (timer.current !== null) clearTimeout(timer.current);
      setText(words);
      timer.current = setTimeout(() => {
        timer.current = null;
        setText(null);
      }, ms);
    },
    [ms]
  );
  useEffect(
    () => () => {
      if (timer.current !== null) clearTimeout(timer.current);
    },
    []
  );
  return [text, say];
}

export function StatusCue({ text, label }: { text: string | null; label: string }) {
  return (
    <span className="status-cue" role="status" aria-label={label}>
      {text ?? ""}
    </span>
  );
}
