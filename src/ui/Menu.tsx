import { Ellipsis } from "lucide-react";
import { useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Button } from "./Button";
import { IconButton } from "./IconButton";
import { cx } from "./cx";
import { useDismiss } from "./useDismiss";
import styles from "./Menu.module.css";

export interface MenuItem {
  id: string;
  label: string;
  /** Names the item when the visible label alone is not enough, for example "Remove Planner". */
  ariaLabel?: string;
  disabled?: boolean;
  /** The page the owner is on, marked for assistive technology and in colour. */
  current?: boolean;
  onSelect: () => void;
}

export interface MenuProps {
  /** What the menu is for, in words: it names both the trigger and the list. */
  label: string;
  items: readonly MenuItem[];
  /** The trigger's icon. Three dots by default. */
  icon?: ReactNode;
  /** A named trigger: the words with a solid caret, in place of the icon button. The list then opens from the words' left edge. */
  text?: string;
  /** Marks the trigger as the place the owner is in, for a menu whose items are pages. */
  current?: boolean;
  /** Opens the list upward from the trigger, for a menu at the foot of the window. */
  above?: boolean;
  /** Opens the list from the trigger's left edge, for a menu at the start of a row. */
  fromStart?: boolean;
  className?: string;
}

/** A button that opens a short list of actions. Escape, a click outside and Tab close it; the arrow keys move through it. */
export function Menu({ label, items, icon, text, current, above, fromStart, className }: MenuProps) {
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
  useDismiss(root, open, () => setOpen(false));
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
      {text ? (
        <Button
          ref={trigger}
          variant="quiet"
          className={styles.named}
          aria-label={label}
          aria-haspopup="menu"
          aria-expanded={open}
          aria-current={current ? "true" : undefined}
          onClick={() => setOpen((was) => !was)}
          onKeyDown={(event) => {
            if (event.key === "Escape") setOpen(false);
            else if (event.key === "ArrowDown") { event.preventDefault(); setOpen(true); requestAnimationFrame(() => focusAt(0)); }
          }}
        >
          <span aria-hidden="true">{text}</span>
          <span className={styles.caret} aria-hidden="true" />
        </Button>
      ) : (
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
      )}
      {open ? (
        <div ref={list} role="menu" aria-label={label} className={cx(styles.list, (text || fromStart) && styles.fromStart, above && styles.above)} onKeyDown={onListKey}>
          {items.map((item) => (
            <button
              key={item.id}
              type="button"
              role="menuitem"
              tabIndex={-1}
              disabled={item.disabled}
              aria-label={item.ariaLabel}
              aria-current={item.current ? "page" : undefined}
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
