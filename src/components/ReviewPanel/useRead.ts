import { useEffect, useRef, useState } from "react";

export type Read<T> =
  | { state: "idle" }
  | { state: "loading" }
  | { state: "ready"; data: T }
  | { state: "failed"; message: string };

interface Held<T> {
  key: string;
  result: { data: T } | { message: string };
}

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

/**
 * One read, named by `key`. What `load` gave is shown only while its key is still the current one: an answer or a
 * failure for something the owner has since left is dropped, whenever it arrives, and never replaces what is current.
 * A null key reads nothing. A changed key is "loading" at once, not for a moment the old answer.
 */
export function useRead<T>(key: string | null, load: () => Promise<T>): Read<T> {
  const [held, setHeld] = useState<Held<T> | null>(null);
  const current = useRef<string | null>(key);
  current.current = key;
  const loader = useRef(load);
  loader.current = load;

  useEffect(() => {
    if (key === null) return;
    let live = true;
    loader.current().then(
      (data) => {
        if (live && current.current === key) setHeld({ key, result: { data } });
      },
      (error) => {
        if (live && current.current === key) setHeld({ key, result: { message: message(error) } });
      }
    );
    return () => {
      live = false;
    };
  }, [key]);

  if (key === null) return { state: "idle" };
  if (held === null || held.key !== key) return { state: "loading" };
  return "data" in held.result ? { state: "ready", data: held.result.data } : { state: "failed", message: held.result.message };
}
