import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Button } from "../../ui";
import "./Wizard.css";

export interface WizardStep {
  id: string;
  title: string;
  /** One sentence under the title: what this step decides and why. */
  hint?: string;
  /** False keeps Next off until this step has what it needs. Default true. */
  ready?: boolean;
  /** The step's fields. Every step stays mounted, so a field keeps what was typed when the user steps back. */
  content: ReactNode;
  /** Rows for the review step: what this step chose. Omit to leave the step out of the review. */
  summary?: Array<{ label: string; value: string }>;
}

export interface WizardProps {
  /** The form's accessible name. */
  label: string;
  steps: WizardStep[];
  /** A live picture of what is being made, shown beside the step on a wide panel and under it on a narrow one. */
  preview?: ReactNode;
  submitLabel: string;
  /** False keeps the final button off, whatever the steps say. */
  canSubmit?: boolean;
  busy?: boolean;
  /** Shown above the footer: a refusal from the last attempt. */
  error?: string | null;
  className?: string;
  onSubmit: (event: FormEvent) => void;
  onCancel: () => void;
  formRef?: React.Ref<HTMLFormElement>;
}

/**
 * One question at a time, a step list that shows where you are, a Review step that lists every choice with a Change link,
 * and Back / Next at the foot. Agents, skills and connections are all made with this one shell, so a person learns it once.
 * Changing something that exists opens the same wizard with its values filled in, so a person never meets a second, different form.
 */
export function Wizard({ label, steps, preview, submitLabel, canSubmit = true, busy = false, error, className, onSubmit, onCancel, formRef }: WizardProps) {
  const [index, setIndex] = useState(0);
  const reviewIndex = steps.length;
  const body = useRef<HTMLDivElement>(null);
  const first = useRef(true);
  const local = useRef<HTMLFormElement | null>(null);
  const setRefs = (node: HTMLFormElement | null) => {
    local.current = node;
    if (typeof formRef === "function") formRef(node);
    else if (formRef) (formRef as { current: HTMLFormElement | null }).current = node;
  };
  const allReady = steps.every((step) => step.ready !== false);

  // A step is reachable once every step before it is ready.
  const reachable = (target: number) => target <= index || steps.slice(0, Math.min(target, steps.length)).every((step) => step.ready !== false);
  const go = (target: number) => { if (target >= 0 && target <= reviewIndex && reachable(target)) setIndex(target); };

  useEffect(() => {
    if (first.current) { first.current = false; local.current?.scrollIntoView?.({ block: "nearest" }); return; }
    body.current?.querySelector<HTMLElement>(`[data-wz-step="${index}"] input:not([type="hidden"]):not([type="file"]), [data-wz-step="${index}"] textarea, [data-wz-step="${index}"] select, [data-wz-review]`)?.focus();
  }, [index]);

  const onReview = index === reviewIndex;
  const current = steps[index];
  return (
    <form ref={setRefs} className={`ap-form wz ${className ?? ""}`.trim()} aria-label={label} onSubmit={(event) => { if (!onReview) { event.preventDefault(); go(index + 1); return; } onSubmit(event); }}>
      <ol className="wz-rail" aria-label="Steps">
        {[...steps.map((step) => step.title), "Review"].map((title, position) => (
          <li key={title} className="wz-rail-item" data-state={position === index ? "current" : position < index ? "done" : "todo"}>
            <button type="button" aria-current={position === index ? "step" : undefined} disabled={!reachable(position)} onClick={() => go(position)}>
              <span className="wz-num" aria-hidden="true">{position < index ? "✓" : position + 1}</span>
              <span>{title}</span>
            </button>
          </li>
        ))}
      </ol>
      <div className="wz-main" ref={body}>
        <div className="wz-steps">
          {steps.map((step, position) => (
            <section key={step.id} className="wz-step" data-wz-step={position} hidden={position !== index}>
              <h3>{step.title}</h3>
              {step.hint ? <p className="wz-hint">{step.hint}</p> : null}
              {step.content}
            </section>
          ))}
          <section className="wz-step" data-wz-step={reviewIndex} hidden={!onReview}>
            <h3 tabIndex={-1} data-wz-review>Review</h3>
            <p className="wz-hint">Check what you chose. Change anything before you create it.</p>
            <dl className="wz-review">
              {steps.flatMap((step, position) => (step.summary ?? []).map((row) => (
                <div key={`${step.id}-${row.label}`} className="wz-review-row">
                  <dt>{row.label}</dt>
                  <dd>{row.value}</dd>
                  <Button variant="quiet" onClick={() => go(position)} aria-label={`Change ${row.label}`}>Change</Button>
                </div>
              )))}
            </dl>
          </section>
        </div>
        {preview ? <aside className="wz-preview" aria-label="Preview">{preview}</aside> : null}
      </div>
      {error ? <p className="wz-error" role="alert">{error}</p> : null}
      <div className="ap-form-foot wz-foot">
        <Button onClick={onCancel} disabled={busy}>Cancel</Button>
        <span className="wz-spacer" />
        {index > 0 ? <Button onClick={() => go(index - 1)} disabled={busy}>Back</Button> : null}
        {onReview ? (
          <Button type="submit" variant="primary" disabled={busy || !allReady || !canSubmit}>{busy ? "Saving…" : submitLabel}</Button>
        ) : (
          <Button type="submit" variant="primary" disabled={busy || current?.ready === false}>Next</Button>
        )}
      </div>
    </form>
  );
}
