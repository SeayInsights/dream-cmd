import type { ReactNode } from "react";
import { cx } from "./cx";
import styles from "./Section.module.css";

export interface SectionProps {
  title: string;
  /** One line under the title saying what the section is for. */
  description?: string;
  /** Buttons that belong to the whole section, shown on the title's row. */
  actions?: ReactNode;
  className?: string;
  children: ReactNode;
}

/** A titled block: a heading, an optional line of help and actions on one row, then the content. */
export function Section({ title, description, actions, className, children }: SectionProps) {
  return (
    <section className={cx(styles.section, className)} aria-label={title}>
      <header className={styles.head}>
        <h3 className={styles.title}>{title}</h3>
        {actions ? <div className={styles.actions}>{actions}</div> : null}
      </header>
      {description ? <p className={styles.description}>{description}</p> : null}
      {children}
    </section>
  );
}
