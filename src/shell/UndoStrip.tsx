import { useCallback, useEffect, useRef, useState } from "react";
import { Button } from "../ui";

type Commit = () => void | Promise<void>;
type Waiting = { commit: Commit; timer: ReturnType<typeof setTimeout> };
export type Undo = {
  held: { key: string; words: string }[];
  /** Hide what was removed and do the removal when `ms` have passed, unless it is undone first. */
  defer: (key: string, words: string, commit: Commit) => void;
  undo: (key: string) => void;
  isHeld: (key: string) => boolean;
};

/**
 * "Removed X. Undo" instead of "Are you sure?": the removal waits a few seconds, out of sight, and Undo just cancels it. Nothing is
 * restored from a copy, so there is no second path that could differ from the first. Leaving the panel finishes the removal at once:
 * the owner asked for it.
 */
export function useUndo(ms = 8000): Undo {
  const [held, setHeld] = useState<{ key: string; words: string }[]>([]);
  // removals being made right now: still out of sight, so a row does not come back for the moment before the list is read again
  const [making, setMaking] = useState<string[]>([]);
  const waiting = useRef(new Map<string, Waiting>());

  const settle = useCallback((key: string, run: boolean) => {
    const entry = waiting.current.get(key);
    if (!entry) return;
    clearTimeout(entry.timer);
    waiting.current.delete(key);
    setHeld((now) => now.filter((item) => item.key !== key));
    if (!run) return;
    const result = entry.commit();
    if (result instanceof Promise) {
      setMaking((now) => [...now, key]);
      const over = () => setMaking((now) => now.filter((item) => item !== key));
      result.then(over, over);
    }
  }, []);

  const defer = useCallback(
    (key: string, words: string, commit: Commit) => {
      settle(key, true);
      waiting.current.set(key, { commit, timer: setTimeout(() => settle(key, true), ms) });
      setHeld((now) => [...now, { key, words }]);
    },
    [ms, settle]
  );
  const undo = useCallback((key: string) => settle(key, false), [settle]);
  const isHeld = useCallback((key: string) => held.some((item) => item.key === key) || making.includes(key), [held, making]);

  useEffect(
    () => () => {
      for (const [key, entry] of [...waiting.current]) {
        clearTimeout(entry.timer);
        waiting.current.delete(key);
        entry.commit();
      }
    },
    []
  );
  return { held, defer, undo, isHeld };
}

/** The live region is always on the page, so the first removal is announced too. */
export function UndoStrip({ undo }: { undo: Undo }) {
  return (
    <div className="undo-strip" role="status" aria-label="Undo">
      {undo.held.map((item) => (
        <span className="undo-item" key={item.key}>
          {item.words}
          <Button onClick={() => undo.undo(item.key)}>Undo</Button>
        </span>
      ))}
    </div>
  );
}
