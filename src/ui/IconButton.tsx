import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";
import { cx } from "./cx";
import styles from "./IconButton.module.css";

export interface IconButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "aria-label" | "title" | "children"> {
  /** What it does, in words. It is the accessible name and the tooltip: an icon button without one cannot be written. */
  label: string;
  /** A longer tooltip than the name, when the name alone leaves something out (a shortcut, what it opens). */
  hint?: string;
  /** The icon, already sized (15px for the standard 28px button). It is hidden from assistive technology. */
  children: ReactNode;
  ref?: Ref<HTMLButtonElement>;
}

/** A square button holding one icon. */
export function IconButton({ label, hint, type = "button", className, children, ...rest }: IconButtonProps) {
  return (
    <button type={type} aria-label={label} title={hint ?? label} className={cx(styles.icon, className)} {...rest}>
      <span aria-hidden="true" className={styles.glyph}>{children}</span>
    </button>
  );
}
