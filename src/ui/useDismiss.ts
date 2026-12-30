import { useEffect, useRef, type RefObject } from "react";

/**
 * Closes a popup when the owner leaves it: a press anywhere outside `root`, focus moving to anything outside it, or the window losing
 * focus. Escape stays with the popup, which also knows where to put the focus back. Pressing the button of another popup is a press
 * outside this one, so opening one closes the others.
 */
export function useDismiss(root: RefObject<HTMLElement | null>, active: boolean, onDismiss: () => void): void {
  const latest = useRef(onDismiss);
  latest.current = onDismiss;
  useEffect(() => {
    if (!active) return;
    const outside = (event: Event) => {
      const target = event.target;
      if (root.current && target instanceof Node && !root.current.contains(target)) latest.current();
    };
    const lost = () => latest.current();
    // capture, so a control that stops the event on its way down cannot keep a popup open
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("focusin", outside);
    window.addEventListener("blur", lost);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("focusin", outside);
      window.removeEventListener("blur", lost);
    };
  }, [root, active]);
}
