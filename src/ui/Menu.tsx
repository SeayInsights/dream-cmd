import { Ellipsis } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { IconButton } from "./IconButton";
import { cx } from "./cx";
import styles from "./Menu.module.css";

export interface MenuItem {
  id: string;
  label: string;
  /** Names the item when the visible label alone is not enough, for example "Remove Planner". */
  ariaLabel?: string;
  disabled?: boolean;
  onSelect: () => void;
}

export interface MenuProps {
  /** What the menu is for, in words: it names both the trigger and the list. */
  label: string;
  items: readonly MenuItem[];
  /** The trigger's icon. Three dots by default. */
  icon?: ReactNode;
  className?: string;
}

/** A button that opens a short list of actions. Escape, a click outside and Tab close it; the arrow keys move through it. */
export function Menu({ label, items, icon, className }: MenuProps) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLSpanElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const focusAt = (index: number) => {
    const found = list.current?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)');
    if (!found || found.length === 0) return;
    found[(index + found.length) % found.length]?.focus();
  };
  const close = (refocus: boolean) => {
    setOpen(false);
    if (refocus) trigger.current?.focus();
  };
  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => { if (root.current && !root.current.contains(event.target as Node)) setOpen(false); };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);
  const onListKey = (event: KeyboardEvent) => {
    const all = [...(list.current?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? [])];
    const at = all.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape") { event.preventDefault(); close(true); }
    else if (event.key === "Tab") setOpen(false);
    else if (event.key === "ArrowDown") { event.preventDefault(); focusAt(at + 1); }
    else if (event.key === "ArrowUp") { event.preventDefault(); focusAt(at - 1); }
    else if (event.key === "Home") { event.preventDefault(); focusAt(0); }
    else if (event.key === "End") { event.preventDefault(); focusAt(-1); }
  };
  return (
    <span ref={root} className={cx(styles.root, className)}>
      <IconButton
        ref={trigger}
        label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((was) => !was)}
        onKeyDown={(event) => {
          if (event.key === "Escape") setOpen(false);
          else if (event.key === "ArrowDown") { event.preventDefault(); setOpen(true); requestAnimationFrame(() => focusAt(0)); }
        }}
      >
        {icon ?? <Ellipsis size={15} />}
      </IconButton>
      {open ? (
        <div ref={list} role="menu" aria-label={label} className={styles.list} onKeyDown={onListKey}>
          {items.map((item) => (
            <button
              key={item.id}
              type="button"
              role="menuitem"
              tabIndex={-1}
              disabled={item.disabled}
              aria-label={item.ariaLabel}
              className={styles.item}
              onClick={() => { close(true); item.onSelect(); }}
            >
              {item.label}
            </button>
          ))}
        </div>
      ) : null}
    </span>
  );
}
