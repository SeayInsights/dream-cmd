import type { CSSProperties, ReactNode } from "react";
import { cx } from "./cx";
import styles from "./Stack.module.css";

/** The steps of the spacing scale, as in tokens.css: half, 1, 1-5, 2, 2-5, 3, 4, 5. */
export type Space = "half" | "1" | "1-5" | "2" | "2-5" | "3" | "4" | "5";

export interface StackProps {
  /** Space between the children, from the scale. */
  gap?: Space;
  /** Lay the children in a row instead of a column. */
  row?: boolean;
  align?: CSSProperties["alignItems"];
  wrap?: boolean;
  className?: string;
  children: ReactNode;
}

/** Spaces its children evenly from the token scale, so a panel does not write its own gap. */
export function Stack({ gap = "2", row = false, align, wrap = false, className, children }: StackProps) {
  return (
    <div className={cx(styles.stack, row && styles.row, wrap && styles.wrap, className)} style={{ gap: `var(--ui-space-${gap})`, alignItems: align }}>
      {children}
    </div>
  );
}
