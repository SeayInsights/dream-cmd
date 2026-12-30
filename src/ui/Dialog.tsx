import { useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Button } from "./Button";
import { cx } from "./cx";
import { useModal } from "./useModal";
import styles from "./Dialog.module.css";

export interface DialogProps {
  /** The accessible name of the dialog; also its heading unless `title` says otherwise. */
  label: string;
  /** The visible heading. Defaults to `label`. */
  title?: string;
  onClose: () => void;
  /** What the close button reads and is named, for example "Close account". */
  closeLabel?: string;
  /** The widest the dialog gets, in pixels. */
  width?: number;
  className?: string;
  children: ReactNode;
}

/** A modal dialog: it sits over the window, takes the keyboard, closes on Escape or a click outside, and gives focus back. */
export function Dialog({ label, title, onClose, closeLabel = "Close", width = 560, className, children }: DialogProps) {
  const box = useRef<HTMLDivElement>(null);
  useModal(box, onClose);
  return createPortal(
    <div className={styles.overlay} onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}>
      <div ref={box} role="dialog" aria-modal="true" aria-label={label} tabIndex={-1} className={cx(styles.dialog, className)} style={{ width: `min(${width}px, 100%)` }}>
        <div className={styles.head}>
          <h2 className={styles.title}>{title ?? label}</h2>
          <Button aria-label={closeLabel} onClick={onClose}>Close</Button>
        </div>
        {children}
      </div>
    </div>,
    document.body,
  );
}
