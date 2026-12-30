import type { SelectHTMLAttributes } from "react";
import { cx } from "./cx";
import styles from "./Select.module.css";

export type SelectProps = SelectHTMLAttributes<HTMLSelectElement>;

/** The app's one dropdown. It is the platform's own choice list, so the keyboard, screen readers and the long-list scroll all work, drawn in the field look with one arrow. */
export function Select({ className, ...rest }: SelectProps) {
  return <select className={cx(styles.select, className)} {...rest} />;
}
