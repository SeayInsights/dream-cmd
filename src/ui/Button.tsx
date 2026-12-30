import type { ButtonHTMLAttributes, Ref } from "react";
import { cx } from "./cx";
import styles from "./Button.module.css";

export type ButtonVariant = "secondary" | "primary" | "danger" | "quiet";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  /** secondary is the outlined default; primary is the one action a panel asks for; danger stops or removes something; quiet has no outline. */
  variant?: ButtonVariant;
  ref?: Ref<HTMLButtonElement>;
}

/** The app's one text button. It is `type="button"` unless a form says otherwise, so it never submits a form by accident. */
export function Button({ variant = "secondary", type = "button", className, ...rest }: ButtonProps) {
  return <button type={type} className={cx(styles.button, styles[variant], className)} {...rest} />;
}
